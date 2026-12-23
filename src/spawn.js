// Runs the wrapped command. Windows needs care: npm, claude and codex are .cmd files there.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

export function findOnWindows(command, env = process.env, cwd = process.cwd()) {
  const pathKey = Object.keys(env).find((key) => key.toLowerCase() === 'path');
  const extensions = (env.PATHEXT || '.COM;.EXE;.BAT;.CMD').split(';').filter(Boolean);
  const names = extensions.some((ext) => command.toLowerCase().endsWith(ext.toLowerCase()))
    ? [command]
    : extensions.map((ext) => command + ext);
  const dirs = /[\\/]/.test(command) ? [cwd] : (env[pathKey] ?? '').split(';').map((dir) => dir.replace(/"/g, '')).filter(Boolean);
  for (const dir of dirs) {
    for (const name of names) {
      const file = path.resolve(dir, name);
      if (fs.statSync(file, { throwIfNoEntry: false })?.isFile()) return file;
    }
  }
  return null;
}

const META = /([()\][%!^"`<>&|;, *?])/g;

/** Quote one argument so cmd.exe passes it on exactly. Batch files that use %* read it twice. */
export function quoteForCmd(value, twice) {
  let out = String(value).replace(/(\\*)"/g, '$1$1\\"').replace(/(\\*)$/, '$1$1');
  out = `"${out}"`.replace(META, '^$1');
  return twice ? out.replace(META, '^$1') : out;
}

export function runCommand([command, ...args]) {
  let file = command;
  let list = args;
  const options = { stdio: 'inherit' };
  if (process.platform === 'win32') {
    file = findOnWindows(command);
    if (!file) return Promise.resolve({ code: 127, error: `Command not found: ${command}` });
    if (/\.(cmd|bat)$/i.test(file)) {
      const twice = /%\*|%~?[1-9]/.test(fs.readFileSync(file, 'latin1'));
      const line = [file.replace(META, '^$1'), ...args.map((arg) => quoteForCmd(arg, twice))].join(' ');
      list = ['/d', '/s', '/c', `"${line}"`];
      file = process.env.ComSpec || 'cmd.exe';
      options.windowsVerbatimArguments = true;
    }
  }
  return new Promise((resolve) => {
    // Ctrl+C reaches the command itself. Stay alive so the receipt still prints.
    const ignore = () => {};
    process.on('SIGINT', ignore);
    const done = (result) => {
      process.off('SIGINT', ignore);
      resolve(result);
    };
    const child = spawn(file, list, options);
    child.on('error', (error) => done({
      code: error.code === 'ENOENT' ? 127 : 126,
      error: error.code === 'ENOENT' ? `Command not found: ${command}` : error.message,
    }));
    child.on('exit', (code, signal) => done({ code: code ?? (signal === 'SIGINT' ? 130 : 1) }));
  });
}
