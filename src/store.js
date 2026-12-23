// Keeps snapshots and receipts in ~/.leftbehind, readable only by you.
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';

const KEEP_DAYS = 30;

export const storeDir = () => process.env.LEFTBEHIND_DIR || path.join(os.homedir(), '.leftbehind');

const safeName = (name) => String(name).replace(/[^A-Za-z0-9_-]/g, '_').slice(0, 100);
const fileFor = (kind, name) => path.join(storeDir(), kind, `${safeName(name)}.json`);

export async function writeJson(file, data) {
  await fs.mkdir(path.dirname(file), { recursive: true, mode: 0o700 });
  const temporary = `${file}.${process.pid}.tmp`;
  await fs.writeFile(temporary, JSON.stringify(data), { mode: 0o600 });
  await fs.rename(temporary, file);
}

async function readJson(file) {
  try {
    return JSON.parse(await fs.readFile(file, 'utf8'));
  } catch (error) {
    if (error.code === 'ENOENT') return null;
    throw error;
  }
}

export const saveSnapshot = (name, snapshot) => writeJson(fileFor('snapshots', name), snapshot);
export const loadSnapshot = (name) => readJson(fileFor('snapshots', name));
export const dropSnapshot = (name) => fs.rm(fileFor('snapshots', name), { force: true });

export async function saveReceipt(result, extra = {}) {
  const name = `${result.to.replace(/[:.]/g, '-')}-${process.pid}`;
  await writeJson(fileFor('receipts', name), { ...result, ...extra });
}

export async function lastReceipt() {
  const dir = path.join(storeDir(), 'receipts');
  const files = (await fs.readdir(dir).catch(() => [])).filter((name) => name.endsWith('.json')).sort();
  return files.length ? readJson(path.join(dir, files.at(-1))) : null;
}

/** Delete snapshots and receipts that are more than 30 days old. */
export async function prune(now = Date.now()) {
  for (const kind of ['snapshots', 'receipts']) {
    const dir = path.join(storeDir(), kind);
    for (const name of await fs.readdir(dir).catch(() => [])) {
      if (!/\.(json|tmp)$/.test(name)) continue;
      const file = path.join(dir, name);
      const stat = await fs.stat(file).catch(() => null);
      if (stat && now - stat.mtimeMs > KEEP_DAYS * 86400000) await fs.rm(file, { force: true });
    }
  }
}
