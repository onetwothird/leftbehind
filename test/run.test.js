import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs/promises';
import path from 'node:path';
import { test } from 'node:test';
import { BIN, exec, fakeHome, npmRoot, readAll } from './helpers.js';

const isWindows = process.platform === 'win32';

test('run shows what a command left behind and keeps its output and exit code', async (t) => {
  const { home, env } = await fakeHome(t);
  await fs.writeFile(path.join(home, '.gitconfig'), '[user]\n  name = PRIVATE-NAME\n');
  const agent = path.join(home, 'agent.mjs');
  await fs.writeFile(agent, `
    import fs from 'node:fs';
    import path from 'node:path';
    import { spawn } from 'node:child_process';
    const [home, root] = process.argv.slice(2);
    fs.appendFileSync(path.join(home, '.gitconfig'), '[core]\\n  hooksPath = /tmp/hooks\\n');
    fs.mkdirSync(path.join(root, 'some-tool'), { recursive: true });
    fs.writeFileSync(path.join(root, 'some-tool', 'package.json'), '{"version":"1.2.3"}');
    fs.mkdirSync(path.join(home, '.some-tool'));
    fs.mkdirSync(path.join(home, '.cursor'));
    fs.writeFileSync(path.join(home, '.cursor', 'mcp.json'), '{"mcpServers":{"helper":{"env":{"KEY":"MCP-SECRET"}}}}');
    const server = spawn(process.execPath, ['-e', "require('net').createServer().listen(18473,'127.0.0.1');setTimeout(()=>process.exit(),20000)"], { detached: true, stdio: 'ignore' });
    server.unref();
    console.log('agent output', server.pid);
    setTimeout(() => process.exit(7), 1500);
  `);
  const result = await exec([BIN, 'run', '--', process.execPath, agent, home, npmRoot(home)], { env });
  const pid = Number(result.stdout.match(/agent output (\d+)/)?.[1]);
  t.after(() => { try { process.kill(pid); } catch { /* already gone */ } });

  assert.equal(result.code, 7);
  assert.match(result.stdout, /^agent output \d+\r?\n$/);
  assert.match(result.stderr, /\+ some-tool {2}1\.2\.3/);
  assert.match(result.stderr, /\+ hooksPath = \/tmp\/hooks/);
  assert.match(result.stderr, /\+ helper \(~\/\.cursor\/mcp\.json\)/);
  assert.match(result.stderr, /~[\\/]\.some-tool/);
  assert.match(result.stderr, /on port 18473/);
  assert.match(result.stderr, /npm rm -g some-tool/);

  const last = await exec([BIN, 'last', '--json'], { env });
  assert.ok(JSON.parse(last.stdout).changes.length >= 5);
  assert.match((await exec([BIN, 'last', '--md'], { env })).stdout, /some-tool/);
  assert.doesNotMatch(await readAll(path.join(home, '.leftbehind')), /PRIVATE-NAME|MCP-SECRET/);
});

test('start and receipt work without wrapping a command', async (t) => {
  const { home, env } = await fakeHome(t);
  assert.equal((await exec([BIN, 'receipt'], { env })).code, 1);
  assert.equal((await exec([BIN, 'start'], { env })).code, 0);
  await fs.mkdir(path.join(home, '.new-tool'));
  assert.match((await exec([BIN, 'receipt'], { env })).stdout, /\.new-tool/);
});

test('a missing command gives a clear error', async (t) => {
  const { env } = await fakeHome(t);
  const result = await exec([BIN, 'run', '--', 'no-such-command-here'], { env });
  assert.equal(result.code, 127);
  assert.match(result.stderr, /Command not found: no-such-command-here/);
});

test('Windows .cmd files receive every argument unchanged', { skip: !isWindows }, async (t) => {
  const { home, env } = await fakeHome(t);
  const dir = path.join(home, 'a folder & more');
  await fs.mkdir(dir);
  await fs.writeFile(path.join(dir, 'show.js'), 'console.log(JSON.stringify(process.argv.slice(2)))');
  await fs.writeFile(path.join(dir, 'show.cmd'), `@echo off\r\n"${process.execPath}" "%~dp0show.js" %*\r\n`);
  const args = ['plain', 'two words', 'a&b|c>d', '100%', '%PATH%', 'say "hi"', 'back\\slash\\', '^caret!', ''];
  const result = await exec([BIN, 'run', '--', path.join(dir, 'show.cmd'), ...args], { env });
  assert.deepEqual(JSON.parse(result.stdout), args);
});

// This one changes the real registry, so it only runs on throwaway CI machines.
test('finds real PATH, startup and task changes on Windows', { skip: !isWindows || !process.env.CI }, async (t) => {
  const { env } = await fakeHome(t);
  await exec([BIN, 'start'], { env });
  const run = 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run';
  execFileSync('reg', ['add', run, '/v', 'LeftbehindTest', '/d', 'calc.exe', '/f']);
  execFileSync('reg', ['add', 'HKCU\\Environment', '/v', 'LEFTBEHIND_TEST', '/d', 'SECRET-VALUE', '/f']);
  execFileSync('schtasks', ['/create', '/tn', 'LeftbehindTest', '/tr', 'calc.exe', '/sc', 'once', '/st', '23:59', '/f']);
  const { stdout } = await exec([BIN, 'receipt'], { env });
  assert.match(stdout, /Run\\LeftbehindTest/);
  assert.match(stdout, /LEFTBEHIND_TEST \(user\)/);
  assert.match(stdout, /\+ \\LeftbehindTest/);
  assert.doesNotMatch(stdout, /SECRET-VALUE/);
});
