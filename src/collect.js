// Takes a snapshot of the places agents, installers and scripts change outside a project.
// Reads only. File contents are never stored: each line is kept as a hash.
// Cron lines are the one exception, and they are stored with secrets hidden.
import { execFile } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { redact } from './text.js';

export const SNAPSHOT_VERSION = 1;
const MAX_FILE_BYTES = 1024 * 1024;
const isWindows = process.platform === 'win32';
const isMac = process.platform === 'darwin';

const hash = (value) => createHash('sha256').update(value).digest('hex').slice(0, 20);

function run(command, args, { emptyOnExit = [] } = {}) {
  return new Promise((resolve, reject) => {
    execFile(command, args, { windowsHide: true, timeout: 15000, maxBuffer: 32 * 1024 * 1024 }, (error, stdout) => {
      if (!error) resolve(stdout);
      else if (emptyOnExit.includes(error.code)) resolve(stdout || '');
      else reject(error);
    });
  });
}

/** List a folder. A missing folder is empty; any other problem is a real failure. */
async function list(dir) {
  try {
    return await fs.readdir(dir, { withFileTypes: true });
  } catch (error) {
    if (error.code === 'ENOENT' || error.code === 'ENOTDIR') return [];
    throw error;
  }
}

// ---------- packages ----------

async function npmPrefix(home) {
  try {
    const rc = await fs.readFile(path.join(home, '.npmrc'), 'utf8');
    const match = rc.match(/^\s*prefix\s*=\s*(.+?)\s*$/m);
    if (match) {
      return match[1]
        .replace(/^["']|["']$/g, '')
        .replace(/^~(?=[\\/]|$)/, () => home)
        .replace(/\$\{(\w+)\}/g, (_, name) => process.env[name] ?? '');
    }
  } catch { /* no .npmrc: use the default below */ }
  if (process.env.npm_config_prefix) return process.env.npm_config_prefix;
  if (isWindows) return path.join(process.env.APPDATA || path.join(home, 'AppData', 'Roaming'), 'npm');
  return path.dirname(path.dirname(process.execPath));
}

async function npmGlobals({ home }) {
  const root = path.join(await npmPrefix(home), ...(isWindows ? [] : ['lib']), 'node_modules');
  const names = [];
  for (const entry of await list(root)) {
    if (entry.name.startsWith('.')) continue;
    if (entry.name.startsWith('@')) {
      for (const child of await list(path.join(root, entry.name))) names.push(`${entry.name}/${child.name}`);
    } else names.push(entry.name);
  }
  const items = {};
  await Promise.all(names.map(async (name) => {
    try {
      items[name] = JSON.parse(await fs.readFile(path.join(root, name, 'package.json'), 'utf8')).version ?? '';
    } catch { items[name] = ''; }
  }));
  return items;
}

async function pythonPackages({ home }) {
  const parents = isWindows
    ? [
        [path.join(process.env.APPDATA || path.join(home, 'AppData', 'Roaming'), 'Python'), ['site-packages']],
        [path.join(process.env.LOCALAPPDATA || path.join(home, 'AppData', 'Local'), 'Programs', 'Python'), ['Lib', 'site-packages']],
      ]
    : [
        [path.join(home, '.local', 'lib'), ['site-packages']],
        ...(isMac ? [[path.join(home, 'Library', 'Python'), ['lib', 'python', 'site-packages']]] : []),
      ];
  const items = {};
  for (const [parent, rest] of parents) {
    for (const version of await list(parent)) {
      for (const entry of await list(path.join(parent, version.name, ...rest))) {
        const match = entry.name.match(/^(.+?)-([^-]+)\.dist-info$/);
        if (match) items[`${match[1]} (${version.name})`] = match[2];
      }
    }
  }
  return items;
}

async function installedTools({ home }) {
  const dirs = [
    path.join(home, '.local', 'bin'),
    path.join(home, 'bin'),
    path.join(home, '.cargo', 'bin'),
    path.join(home, 'go', 'bin'),
    path.join(home, '.bun', 'bin'),
    path.join(home, '.deno', 'bin'),
    path.join(home, '.dotnet', 'tools'),
    ...(isMac ? ['/opt/homebrew/Cellar', '/opt/homebrew/Caskroom', '/usr/local/Cellar', '/usr/local/Caskroom'] : []),
    ...(!isWindows ? ['/usr/local/bin'] : []),
  ];
  const items = {};
  for (const dir of dirs) {
    for (const entry of await list(dir)) {
      if (!entry.name.startsWith('.')) items[path.join(dir, entry.name)] = '';
    }
  }
  return items;
}

// ---------- files ----------

const SETTINGS_FILES = [
  '.bashrc', '.bash_profile', '.bash_login', '.profile', '.zshrc', '.zshenv', '.zprofile', '.zlogin',
  '.config/fish/config.fish', '.gitconfig', '.config/git/config', '.gitignore_global',
  '.npmrc', '.yarnrc', '.yarnrc.yml', '.bunfig.toml', '.condarc', '.pypirc', '.netrc', '_netrc',
  '.config/pip/pip.conf', 'pip/pip.ini', '.pip/pip.conf',
  '.cargo/config.toml', '.cargo/credentials.toml', '.docker/config.json', '.kube/config',
  '.aws/config', '.aws/credentials', '.git-credentials',
  '.ssh/config', '.ssh/authorized_keys', '.ssh/known_hosts',
  '.claude/settings.json', '.claude/CLAUDE.md', '.codex/config.toml', '.codex/AGENTS.md', '.gemini/settings.json',
  'Documents/PowerShell/Microsoft.PowerShell_profile.ps1', 'Documents/PowerShell/profile.ps1',
  'Documents/WindowsPowerShell/Microsoft.PowerShell_profile.ps1', 'Documents/WindowsPowerShell/profile.ps1',
  '.config/powershell/Microsoft.PowerShell_profile.ps1',
];

export async function fingerprint(file) {
  let stat;
  try {
    stat = await fs.stat(file);
  } catch (error) {
    if (error.code === 'ENOENT' || error.code === 'ENOTDIR') return null;
    throw error;
  }
  if (!stat.isFile()) return null;
  if (stat.size > MAX_FILE_BYTES) return { hash: `${stat.size}:${stat.mtimeMs}`, lines: null };
  const text = await fs.readFile(file, 'utf8');
  return { hash: hash(text), lines: text.split(/\r?\n/).filter((line) => line.trim()).map(hash) };
}

async function settingsFiles({ home }) {
  const files = SETTINGS_FILES.map((name) => path.join(home, name));
  if (isWindows) {
    files.push(path.join(process.env.APPDATA || path.join(home, 'AppData', 'Roaming'), 'pip', 'pip.ini'));
    files.push(path.join(process.env.SystemRoot || 'C:\\Windows', 'System32', 'drivers', 'etc', 'hosts'));
  } else files.push('/etc/hosts');
  for (const entry of await list(path.join(home, '.ssh'))) {
    if (entry.isFile()) files.push(path.join(home, '.ssh', entry.name));
  }
  const items = {};
  await Promise.all([...new Set(files)].map(async (file) => {
    const print = await fingerprint(file);
    if (print) items[file] = print;
  }));
  return items;
}

const HOME_NOISE = /^(ntuser\.|\.leftbehind$|\.claude\.json|\.DS_Store$|\.CFUserTextEncoding$|\.Trash$|\.viminfo|\.lesshst|\.wget-hsts|\..*history$|.*\.(lock|tmp|swp|log)$)/i;

async function homeFolder({ home }) {
  const items = {};
  const known = new Set(SETTINGS_FILES);
  for (const entry of await list(home)) {
    if (!HOME_NOISE.test(entry.name) && !known.has(entry.name)) {
      items[path.join(home, entry.name)] = entry.isDirectory() ? 'folder' : 'file';
    }
  }
  return items;
}

const MCP_FILES = ['.claude.json', '.cursor/mcp.json', '.gemini/settings.json', '.codeium/windsurf/mcp_config.json'];

async function mcpServers({ home }) {
  const items = {};
  for (const name of MCP_FILES) {
    let text;
    try {
      text = await fs.readFile(path.join(home, name), 'utf8');
    } catch (error) {
      if (error.code === 'ENOENT' || error.code === 'ENOTDIR') continue;
      throw error;
    }
    if (!text.trim()) continue;
    for (const [server, config] of Object.entries(JSON.parse(text).mcpServers ?? {})) {
      items[`${server} (~/${name})`] = hash(JSON.stringify(config));
    }
  }
  return items;
}

// ---------- Windows registry ----------

/** Parse `reg query` output into [{ key, name, type, value }]. */
export function parseReg(output) {
  const rows = [];
  let key = '';
  for (const line of output.split(/\r?\n/)) {
    if (/^HKEY_/.test(line)) {
      key = line.trim();
      rows.push({ key });
      continue;
    }
    const match = line.match(/^ {4}(.+?) {4}(REG_\w+)(?: {4}(.*))?$/);
    if (match) rows.push({ key, name: match[1], type: match[2], value: match[3] ?? '' });
  }
  return rows;
}

const reg = async (key, ...extra) => parseReg(await run('reg', ['query', key, ...extra]));
// `reg` exits with 1 when a key does not exist, which is normal for the startup keys.
const regOptional = async (key, ...extra) => parseReg(await run('reg', ['query', key, ...extra], { emptyOnExit: [1] }));

const USER_ENV = 'HKCU\\Environment';
const MACHINE_ENV = 'HKLM\\SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment';

async function environment() {
  const [user, machine] = await Promise.all([reg(USER_ENV), reg(MACHINE_ENV)]);
  const pathItems = {};
  const variables = {};
  for (const [scope, rows] of [['user', user], ['machine', machine]]) {
    for (const row of rows) {
      if (!row.name) continue;
      if (row.name.toLowerCase() === 'path') {
        for (const part of row.value.split(';')) {
          const folder = part.trim().replace(/(?<!:)[\\/]+$/, '');
          if (folder) pathItems[`${folder} (${scope})`] = '';
        }
      } else variables[`${row.name} (${scope})`] = hash(row.value);
    }
  }
  return { pathItems, variables };
}

async function windowsStartup() {
  const keys = ['HKCU', 'HKLM'].flatMap((hive) =>
    ['Run', 'RunOnce'].map((name) => `${hive}\\Software\\Microsoft\\Windows\\CurrentVersion\\${name}`));
  const items = {};
  const results = await Promise.all(keys.map((key) => regOptional(key)));
  results.forEach((rows, index) => {
    for (const row of rows) if (row.name) items[`${keys[index]}\\${row.name}`] = hash(row.value);
  });
  const folders = [
    [process.env.APPDATA, 'Microsoft\\Windows\\Start Menu\\Programs\\Startup'],
    [process.env.ProgramData, 'Microsoft\\Windows\\Start Menu\\Programs\\StartUp'],
  ];
  for (const [base, rest] of folders) {
    if (!base) continue;
    for (const entry of await list(path.join(base, rest))) {
      if (entry.name.toLowerCase() !== 'desktop.ini') items[path.join(base, rest, entry.name)] = '';
    }
  }
  return items;
}

export function parseTasks(output) {
  const items = {};
  for (const line of output.split(/\r?\n/)) {
    const task = line.match(/^"(\\[^"]*)"/)?.[1];
    if (task && !task.startsWith('\\Microsoft\\')) items[task] = '';
  }
  return items;
}

const windowsTasks = async () => parseTasks(await run('schtasks', ['/query', '/fo', 'csv', '/nh']));

async function windowsServices() {
  const root = 'HKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Services\\';
  const items = {};
  for (const row of await reg('HKLM\\SYSTEM\\CurrentControlSet\\Services')) {
    const name = row.key.slice(root.length);
    // Names ending in _1a2b3 are per-login copies that Windows makes itself.
    if (!row.name && row.key.startsWith(root) && !/_[0-9a-f]{4,8}$/i.test(name)) items[name] = '';
  }
  return items;
}

// ---------- startup on macOS and Linux ----------

async function unixStartup({ home }) {
  const dirs = isMac
    ? [path.join(home, 'Library/LaunchAgents'), '/Library/LaunchAgents', '/Library/LaunchDaemons']
    : [path.join(home, '.config/autostart'), path.join(home, '.config/systemd/user'), '/etc/systemd/system', '/etc/cron.d'];
  const items = {};
  for (const dir of dirs) {
    for (const entry of await list(dir)) {
      const file = path.join(dir, entry.name);
      let print = null;
      try { print = await fingerprint(file); } catch { /* unreadable: its name is still useful */ }
      items[file] = print?.hash ?? '';
    }
  }
  return items;
}

async function crontab() {
  let output;
  try {
    output = await run('crontab', ['-l'], { emptyOnExit: [1] });
  } catch (error) {
    if (error.code === 'ENOENT') return {};
    throw error;
  }
  const items = {};
  for (const line of output.split('\n')) if (line.trim() && !line.startsWith('#')) items[redact(line)] = hash(line);
  return items;
}

// ---------- programs still listening ----------

const isLocal = (address) => /^(127\.|\[?::1\]?$|localhost$|\[?::ffff:127\.)/.test(address);

function addListener(items, name, address, port, pid) {
  // High ports are handed out at random by the system, so they are noise here.
  if (!port || port >= (process.platform === 'linux' ? 32768 : 49152)) return;
  const key = `${name} on port ${port}`;
  const open = !isLocal(address) || items[key]?.open === true;
  items[key] = { open, pid };
}

export function parseNetstat(output, names = new Map()) {
  const items = {};
  for (const line of output.split(/\r?\n/)) {
    // The state word is translated on some systems, so match on the remote address instead.
    const match = line.match(/^\s*TCP\s+(\S+):(\d+)\s+(?:0\.0\.0\.0|\[::\]):0\s+\S+\s+(\d+)\s*$/);
    if (match) addListener(items, names.get(match[3]) ?? 'unknown program', match[1], Number(match[2]), Number(match[3]));
  }
  return items;
}

export function parseLsof(output) {
  const items = {};
  for (const line of output.split('\n').slice(1)) {
    const match = line.match(/^(\S+)\s+(\d+)\s.*\sTCP\s+(\S+):(\d+)\s+\(LISTEN\)/);
    if (match) addListener(items, match[1], match[3], Number(match[4]), Number(match[2]));
  }
  return items;
}

export function parseSs(output) {
  const items = {};
  for (const line of output.split('\n')) {
    const match = line.match(/^LISTEN\s+\d+\s+\d+\s+(\S+):(\d+)\s+\S+(?:\s+users:\(\("([^"]+)",pid=(\d+))?/);
    if (match) addListener(items, match[3] ?? 'unknown program', match[1], Number(match[2]), Number(match[4]) || null);
  }
  return items;
}

async function listeners() {
  if (isWindows) {
    const [netstat, tasks] = await Promise.all([
      run('netstat', ['-ano']),
      run('tasklist', ['/fo', 'csv', '/nh']),
    ]);
    const names = new Map();
    for (const line of tasks.split(/\r?\n/)) {
      const match = line.match(/^"([^"]*)","(\d+)"/);
      if (match) names.set(match[2], match[1]);
    }
    return parseNetstat(netstat, names);
  }
  if (isMac) return parseLsof(await run('lsof', ['-nP', '-iTCP', '-sTCP:LISTEN'], { emptyOnExit: [1] }));
  return parseSs(await run('ss', ['-Hltnp']));
}

// ---------- snapshot ----------

export async function takeSnapshot({ home = os.homedir() } = {}) {
  const context = { home };
  const sections = {};
  const add = async (name, collect) => {
    try {
      sections[name] = { ok: true, items: await collect(context) };
    } catch (error) {
      sections[name] = { ok: false, error: String(error.code ?? error.message), items: {} };
    }
  };
  const env = isWindows ? environment() : null;
  env?.catch(() => {}); // reported through the sections that use it
  await Promise.all([
    add('npm', npmGlobals),
    add('python', pythonPackages),
    add('tools', installedTools),
    add('files', settingsFiles),
    add('home', homeFolder),
    add('mcp', mcpServers),
    add('listeners', listeners),
    ...(isWindows
      ? [
          add('path', async () => (await env).pathItems),
          add('env', async () => (await env).variables),
          add('startup', windowsStartup),
          add('tasks', windowsTasks),
          add('services', windowsServices),
        ]
      : [add('startup', unixStartup), add('cron', crontab)]),
  ]);
  return { version: SNAPSHOT_VERSION, platform: process.platform, home, takenAt: new Date().toISOString(), sections };
}
