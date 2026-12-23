import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import path from 'node:path';
import { test } from 'node:test';
import { withHooks, withoutHooks } from '../src/hooks.js';
import { BIN, exec, fakeHome, npmRoot } from './helpers.js';

const other = { hooks: [{ type: 'command', command: 'echo hi' }] };

test('adding hooks keeps the ones you have, and removing puts everything back', () => {
  const settings = { model: 'opus', hooks: { SessionStart: [other], Stop: [other] } };
  const once = withHooks(settings, '/x/leftbehind.js');
  assert.equal(once.hooks.SessionStart.length, 2);
  assert.deepEqual(withHooks(once, '/x/leftbehind.js'), once);
  assert.deepEqual(withoutHooks(once), settings);
  assert.deepEqual(withoutHooks(withHooks({}, '/x/leftbehind.js')), {});
});

test('installs into settings.json with a backup, and refuses a broken file', async (t) => {
  const { home, env } = await fakeHome(t);
  const file = path.join(home, '.claude', 'settings.json');
  await fs.mkdir(path.dirname(file));
  await fs.writeFile(file, '{"model":"opus"}');
  assert.equal((await exec([BIN, 'install-hook'], { env })).code, 0);
  const saved = JSON.parse(await fs.readFile(file, 'utf8'));
  assert.equal(saved.model, 'opus');
  assert.equal(saved.hooks.SessionEnd[0].hooks[0].args[0], BIN);
  assert.equal(await fs.readFile(`${file}.before-leftbehind`, 'utf8'), '{"model":"opus"}');
  assert.equal((await exec([BIN, 'uninstall-hook'], { env })).code, 0);
  assert.deepEqual(JSON.parse(await fs.readFile(file, 'utf8')), { model: 'opus' });

  await fs.writeFile(file, '{ // comment\n}');
  const broken = await exec([BIN, 'install-hook'], { env });
  assert.equal(broken.code, 1);
  assert.equal(await fs.readFile(file, 'utf8'), '{ // comment\n}');
});

test('a Claude Code session gets a receipt, and the next one mentions it', async (t) => {
  const { home, env } = await fakeHome(t);
  const hook = (action, id) => exec([BIN, 'hook', action], { env, input: JSON.stringify({ session_id: id, cwd: '/work' }) });
  assert.deepEqual(await hook('start', 'one'), { code: 0, stdout: '', stderr: '' });
  const dir = path.join(npmRoot(home), 'left-pad');
  await fs.mkdir(dir, { recursive: true });
  await fs.writeFile(path.join(dir, 'package.json'), '{"version":"1.3.0"}');
  assert.equal((await hook('start', 'one')).stdout, ''); // resuming keeps the first snapshot
  const end = await hook('end', 'one');
  assert.equal(end.code, 2);
  assert.match(end.stderr, /\+ left-pad {2}1\.3\.0/);
  const next = await hook('start', 'two');
  assert.match(JSON.parse(next.stdout).systemMessage, /leftbehind last/);
});

test('a hook with bad input stays quiet', async (t) => {
  const { env } = await fakeHome(t);
  assert.deepEqual(await exec([BIN, 'hook', 'start'], { env, input: 'nope' }), { code: 0, stdout: '', stderr: '' });
});
