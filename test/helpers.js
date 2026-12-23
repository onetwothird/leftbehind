import { spawn } from 'node:child_process';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

export const BIN = fileURLToPath(new URL('../bin/leftbehind.js', import.meta.url));

/** A throwaway home folder, so tests never touch the real one. */
export async function fakeHome(t) {
  const home = await fs.mkdtemp(path.join(os.tmpdir(), 'leftbehind-test-'));
  t.after(() => fs.rm(home, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }));
  const env = {
    ...process.env,
    HOME: home,
    USERPROFILE: home,
    APPDATA: path.join(home, 'AppData', 'Roaming'),
    LOCALAPPDATA: path.join(home, 'AppData', 'Local'),
    CLAUDE_CONFIG_DIR: path.join(home, '.claude'),
    npm_config_prefix: path.join(home, 'npm-global'),
    NO_COLOR: '1',
  };
  delete env.LEFTBEHIND_DIR;
  return { home, env };
}

export function exec(args, { env, input = '' } = {}) {
  return new Promise((resolve, reject) => {
    const child = spawn(process.execPath, args, { env, stdio: ['pipe', 'pipe', 'pipe'] });
    let stdout = '';
    let stderr = '';
    child.stdout.on('data', (chunk) => { stdout += chunk; });
    child.stderr.on('data', (chunk) => { stderr += chunk; });
    child.on('error', reject);
    child.on('close', (code) => resolve({ code, stdout, stderr }));
    child.stdin.end(input);
  });
}

export const npmRoot = (home) =>
  path.join(home, 'npm-global', ...(process.platform === 'win32' ? [] : ['lib']), 'node_modules');

export async function readAll(dir) {
  let text = '';
  for (const entry of await fs.readdir(dir, { recursive: true, withFileTypes: true })) {
    if (entry.isFile()) text += await fs.readFile(path.join(entry.parentPath, entry.name), 'utf8');
  }
  return text;
}
