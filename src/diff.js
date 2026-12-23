// Compares two snapshots and explains each difference.
import fs from 'node:fs/promises';
import path from 'node:path';
import { createHash } from 'node:crypto';
import { clean, redact } from './text.js';

const hash = (value) => createHash('sha256').update(value).digest('hex').slice(0, 20);
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

export const SECTIONS = {
  startup: 'Starts by itself',
  tasks: 'Scheduled tasks',
  services: 'Windows services',
  cron: 'Cron jobs',
  listeners: 'Still running',
  path: 'PATH',
  env: 'Environment variables',
  mcp: 'MCP servers',
  files: 'Settings files',
  npm: 'Global npm packages',
  python: 'Python packages',
  tools: 'Command-line tools',
  home: 'New in your home folder',
};

// Files that hold keys or passwords: report that they changed, never show a line.
const PRIVATE_FILE = /(\.git-credentials|[._]netrc|\.npmrc|\.pypirc|\.yarnrc(\.yml)?|\.aws[\\/]credentials|credentials\.toml|\.docker[\\/]config\.json|\.kube[\\/]config|\.ssh[\\/](?!config$|authorized_keys$|known_hosts$)[^\\/]+)$/i;

// Only suggest a command when the name is plain, so a hostile name cannot become part of it.
const PLAIN = /^[A-Za-z0-9@][A-Za-z0-9@._/-]*$/;
const PLAIN_WINDOWS = /^[A-Za-z0-9\\][A-Za-z0-9\\ ._-]*$/;

function undoFor(section, kind, name, before, after, platform) {
  if (section === 'npm' && PLAIN.test(name)) {
    if (kind === 'added') return `npm rm -g ${name}`;
    if (before && PLAIN.test(before)) return `npm i -g ${name}@${before}`;
  }
  if (kind !== 'added') return null;
  if (section === 'tasks' && PLAIN_WINDOWS.test(name)) return `schtasks /delete /tn "${name}"`;
  if (section === 'startup' && platform === 'win32' && /^HK(CU|LM)\\/.test(name) && PLAIN_WINDOWS.test(name)) {
    const cut = name.lastIndexOf('\\');
    return `reg delete "${name.slice(0, cut)}" /v "${name.slice(cut + 1)}"`;
  }
  if (section === 'listeners' && Number.isInteger(after?.pid)) {
    return platform === 'win32' ? `taskkill /pid ${after.pid}` : `kill ${after.pid}`;
  }
  return null;
}

function warningFor(section, kind, name, after, addedLines) {
  if (kind === 'removed') return null;
  if (['startup', 'tasks', 'services', 'cron'].includes(section)) return 'runs again without you starting it';
  if (section === 'mcp') return 'your AI agents can use this in later sessions';
  if (section === 'listeners' && after.open) return 'other devices on your network may be able to reach it';
  if (section !== 'files') return null;
  if (/authorized_keys$/.test(name)) return 'controls who can log in to this computer';
  if (/[\\/]etc[\\/]hosts$/.test(name)) return 'controls where website names lead';
  if (/(\.gitconfig|git[\\/]config)$/.test(name) && addedLines.some((line) => /hookspath|sshcommand|fsmonitor|insteadof|helper|^\s*pager/i.test(line))) {
    return 'can run a program or redirect Git in every repository';
  }
  if (addedLines.some((line) => /\b(curl|wget|iwr|irm|Invoke-WebRequest|Invoke-RestMethod)\b.*\|/i.test(line))) {
    return 'downloads and runs code when your shell opens';
  }
  return null;
}

/** Find which lines are new by comparing the current file with the stored line hashes. */
async function changedLines(file, before, after) {
  if (after && !after.lines) return { added: [], removed: 0 };
  const old = new Map();
  for (const line of before?.lines ?? []) old.set(line, (old.get(line) ?? 0) + 1);
  const fresh = [];
  for (const line of after?.lines ?? []) {
    const count = old.get(line) ?? 0;
    if (count) old.set(line, count - 1);
    else fresh.push(line);
  }
  const removed = before?.lines === null ? 0 : [...old.values()].reduce((sum, count) => sum + count, 0);
  if (!fresh.length) return { added: [], removed };
  const text = await fs.readFile(file, 'utf8').catch(() => '');
  const wanted = new Map();
  for (const line of fresh) wanted.set(line, (wanted.get(line) ?? 0) + 1);
  // Walk backwards: when a line was duplicated, the later copy is the likely new one.
  const added = [];
  for (const line of text.split(/\r?\n/).reverse()) {
    const key = hash(line);
    const count = line.trim() ? wanted.get(key) ?? 0 : 0;
    if (count) {
      wanted.set(key, count - 1);
      added.unshift(line);
    }
  }
  return { added, removed };
}

function shorten(name, home) {
  return name.startsWith(home + path.sep) ? '~' + name.slice(home.length) : name;
}

export async function compare(before, after) {
  if (before.version !== after.version || before.platform !== after.platform) {
    throw new Error('These snapshots come from different versions or systems and cannot be compared.');
  }
  const changes = [];
  const unchecked = [];
  for (const section of Object.keys(SECTIONS)) {
    const old = before.sections[section];
    const now = after.sections[section];
    if (!old && !now) continue;
    // A half-read section would look like things were added or removed, so skip it and say so.
    if (!old?.ok || !now?.ok) {
      unchecked.push(section);
      continue;
    }
    const names = [...new Set([...Object.keys(old.items), ...Object.keys(now.items)])].sort();
    for (const name of names) {
      const a = Object.hasOwn(old.items, name) ? old.items[name] : undefined;
      const b = Object.hasOwn(now.items, name) ? now.items[name] : undefined;
      const kind = a === undefined ? 'added' : b === undefined ? 'removed' : 'changed';
      if (kind === 'changed') {
        if (section === 'home' || same(a, b)) continue;
        if (section === 'listeners' && a.open === b.open) continue; // only its process id changed
      }
      if (section === 'home' && kind === 'removed') continue;
      if (section === 'listeners' && kind === 'removed') continue;

      let lines = [];
      let removedLines = 0;
      if (section === 'files' && kind !== 'removed') {
        const found = await changedLines(name, a, b);
        lines = found.added;
        removedLines = found.removed;
        if (!lines.length && !removedLines && b.lines && a?.lines) continue; // only blank lines moved
      }
      const isPrivate = section === 'files' && PRIVATE_FILE.test(name);
      let detail = '';
      if (section === 'npm' || section === 'python') {
        detail = kind === 'changed' ? `${a || '?'} -> ${b || '?'}` : a ?? b;
      } else if (section === 'files' && kind === 'changed') {
        detail = b.lines && a.lines ? `+${lines.length} -${removedLines} ${lines.length + removedLines === 1 ? 'line' : 'lines'}` : 'changed';
      }
      changes.push({
        section,
        kind,
        name: clean(shorten(name, after.home)),
        detail: clean(detail),
        lines: isPrivate ? [] : lines.slice(0, 5).map((line) => redact(line)),
        moreLines: isPrivate ? 0 : Math.max(0, lines.length - 5),
        private: isPrivate,
        warning: warningFor(section, kind, name, b, lines),
        undo: undoFor(section, kind, name, a, b, after.platform),
      });
    }
  }
  return { from: before.takenAt, to: after.takenAt, changes, unchecked };
}
