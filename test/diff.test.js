import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import path from 'node:path';
import { test } from 'node:test';
import { fingerprint } from '../src/collect.js';
import { compare } from '../src/diff.js';
import { toMarkdown, toText } from '../src/report.js';
import { fakeHome } from './helpers.js';

const snap = (sections, extra = {}) => ({
  version: 1,
  platform: 'win32',
  home: path.resolve('/home/me'),
  takenAt: '2026-01-01T00:00:00.000Z',
  sections: Object.fromEntries(Object.entries(sections).map(([name, items]) => [name, items.sections ?? { ok: true, items }])),
  ...extra,
});

test('reports packages with an undo command', async () => {
  const { changes } = await compare(
    snap({ npm: { tsx: '4.0.0', old: '1.0.0' } }),
    snap({ npm: { tsx: '4.1.0', '@a/b': '2.0.0' } }),
  );
  assert.deepEqual(changes.map((change) => [change.name, change.kind, change.undo]), [
    ['@a/b', 'added', 'npm rm -g @a/b'],
    ['old', 'removed', 'npm i -g old@1.0.0'],
    ['tsx', 'changed', 'npm i -g tsx@4.0.0'],
  ]);
});

test('never builds an undo command from a strange name', async () => {
  const key = 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run\\';
  const { changes } = await compare(
    snap({ npm: {}, startup: {}, tasks: {} }),
    snap({ npm: { 'x; rm -rf ~': '1' }, startup: { [`${key}a" & calc`]: 'h', [`${key}Good App`]: 'h' }, tasks: { '\\a"&b': '' } }),
  );
  const undo = changes.map((change) => change.undo).filter(Boolean);
  assert.deepEqual(undo, [`reg delete "${key.slice(0, -1)}" /v "Good App"`]);
});

test('a check that failed is reported, not mistaken for removals', async () => {
  const failed = { sections: { ok: false, error: 'EPERM', items: {} } };
  const result = await compare(snap({ services: { a: '', b: '' }, npm: {} }), snap({ services: failed, npm: {} }));
  assert.deepEqual(result.changes, []);
  assert.deepEqual(result.unchecked, ['services']);
  assert.match(toText(result), /Could not check: Windows services/);
});

test('a program that only restarted is not a change, but opening up to the network is', async () => {
  const before = snap({ listeners: { a: { open: false, pid: 1 }, b: { open: false, pid: 2 } } });
  const after = snap({ listeners: { a: { open: false, pid: 9 }, b: { open: true, pid: 2 } } });
  const { changes } = await compare(before, after);
  assert.equal(changes.length, 1);
  assert.match(changes[0].warning, /network/);
});

test('shows new lines, hides secrets and warns about risky ones', async (t) => {
  const { home } = await fakeHome(t);
  const files = {
    '.gitconfig': ['[user]\n name = Me\n', '[user]\n name = Me\n[core]\n hooksPath = /tmp/hooks\n'],
    '.npmrc': ['a=1\n', 'a=1\n//registry/:_authToken=npm_verysecretvalue\n'],
    '.bashrc': ['alias a=b\nalias a=b\n', 'alias a=b\nalias a=b\nalias a=b\nexport MY_TOKEN=s3cr3t\n'],
    '.zshrc': ['x\n', 'x\n\n\n'],
  };
  const collect = async () => Object.fromEntries(await Promise.all(
    Object.keys(files).map(async (name) => [path.join(home, name), await fingerprint(path.join(home, name))]),
  ));
  for (const [name, [text]] of Object.entries(files)) await fs.writeFile(path.join(home, name), text);
  const before = snap({ files: await collect() }, { home });
  for (const [name, [, text]] of Object.entries(files)) await fs.writeFile(path.join(home, name), text);
  const result = await compare(before, snap({ files: await collect() }, { home }));
  const byName = Object.fromEntries(result.changes.map((change) => [change.name.slice(2), change]));

  assert.deepEqual(Object.keys(byName).sort(), ['.bashrc', '.gitconfig', '.npmrc']);
  assert.deepEqual(byName['.gitconfig'].lines, ['[core]', 'hooksPath = /tmp/hooks']);
  assert.match(byName['.gitconfig'].warning, /every repository/);
  assert.equal(byName['.npmrc'].private, true);
  assert.deepEqual(byName['.npmrc'].lines, []);
  assert.deepEqual(byName['.bashrc'].lines, ['alias a=b', 'export MY_TOKEN=[hidden]']);
  for (const text of [toText(result), toMarkdown(result), JSON.stringify(result), JSON.stringify(before)]) {
    assert.doesNotMatch(text, /s3cr3t|verysecret/);
  }
});
