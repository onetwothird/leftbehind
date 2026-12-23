// Connects leftbehind to Claude Code, so every session gets a receipt.
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { takeSnapshot } from './collect.js';
import { compare } from './diff.js';
import { toText } from './report.js';
import { dropSnapshot, lastReceipt, loadSnapshot, prune, saveReceipt, saveSnapshot } from './store.js';

const SCRIPT = fileURLToPath(new URL('../bin/leftbehind.js', import.meta.url));
const EVENTS = { SessionStart: 'start', SessionEnd: 'end' };

export const settingsPath = () =>
  path.join(process.env.CLAUDE_CONFIG_DIR || path.join(os.homedir(), '.claude'), 'settings.json');

const isOurs = (hook) => Array.isArray(hook?.args) && hook.args[1] === 'hook' && path.basename(String(hook.args[0])) === 'leftbehind.js';

export function withoutHooks(settings) {
  const next = structuredClone(settings);
  for (const event of Object.keys(EVENTS)) {
    const groups = next.hooks?.[event];
    if (!Array.isArray(groups)) continue;
    const kept = groups
      .map((group) => (Array.isArray(group.hooks) && group.hooks.some(isOurs)
        ? { ...group, hooks: group.hooks.filter((hook) => !isOurs(hook)) }
        : group))
      .filter((group, index) => !(groups[index].hooks?.length && !group.hooks.length));
    if (kept.length) next.hooks[event] = kept;
    else delete next.hooks[event];
  }
  if (next.hooks && !Object.keys(next.hooks).length) delete next.hooks;
  return next;
}

export function withHooks(settings, script = SCRIPT) {
  const next = withoutHooks(settings);
  next.hooks ??= {};
  for (const [event, action] of Object.entries(EVENTS)) {
    // Claude Code allows only 1.5 seconds at the end of a session unless a hook asks for more.
    const hook = { type: 'command', command: process.execPath, args: [script, 'hook', action], timeout: 30 };
    next.hooks[event] = [...(next.hooks[event] ?? []), { hooks: [hook] }];
  }
  return next;
}

async function editSettings(edit) {
  const file = settingsPath();
  let text = null;
  try {
    text = await fs.readFile(file, 'utf8');
  } catch (error) {
    if (error.code !== 'ENOENT') throw error;
  }
  let settings = {};
  if (text?.trim()) {
    try {
      settings = JSON.parse(text);
    } catch {
      throw new Error(`${file} is not valid JSON, so I left it alone. Fix it and try again.`);
    }
  }
  const next = edit(settings);
  if (JSON.stringify(next) === JSON.stringify(settings)) return { file, changed: false };
  if (text !== null) await fs.writeFile(`${file}.before-leftbehind`, text, { mode: 0o600 });
  await fs.mkdir(path.dirname(file), { recursive: true });
  await fs.writeFile(file, JSON.stringify(next, null, 2) + '\n');
  return { file, changed: true };
}

export async function installHooks() {
  if (/[\\/]_npx[\\/]/.test(SCRIPT)) {
    throw new Error('npx keeps leftbehind in a temporary folder. Install it with "npm install -g" first, then run this again.');
  }
  return editSettings((settings) => withHooks(settings));
}

export const uninstallHooks = () => editSettings(withoutHooks);

async function readStdin() {
  if (process.stdin.isTTY) return {};
  let text = '';
  for await (const chunk of process.stdin) text += chunk;
  try {
    return JSON.parse(text);
  } catch {
    return {};
  }
}

/** Runs inside Claude Code. It must never get in the way of a session, so problems are only noted. */
export async function runHook(action) {
  try {
    const input = await readStdin();
    if (!input.session_id) return 0;
    const name = `claude-${input.session_id}`;
    if (action === 'start') {
      // Resuming or compacting keeps the first snapshot, so the receipt covers the whole session.
      if (await loadSnapshot(name)) return 0;
      const previous = await lastReceipt();
      await saveSnapshot(name, await takeSnapshot());
      await prune();
      if (previous?.agent && previous.changes.length) {
        const count = previous.changes.length;
        process.stdout.write(JSON.stringify({
          systemMessage: `leftbehind: your last session changed ${count} thing${count === 1 ? '' : 's'} outside the project. Run "leftbehind last" to see the receipt.`,
        }));
      }
      return 0;
    }
    if (action === 'end') {
      const before = await loadSnapshot(name);
      if (!before) return 0;
      const result = await compare(before, await takeSnapshot());
      await saveReceipt(result, { agent: 'claude-code', project: input.cwd });
      await dropSnapshot(name);
      if (!result.changes.length) return 0;
      process.stderr.write('\n' + toText(result));
      return 2; // For SessionEnd this only means "show this text to the user".
    }
  } catch (error) {
    process.stderr.write(`leftbehind: ${error.message}\n`);
  }
  return 0;
}
