import fs from 'node:fs/promises';
import { takeSnapshot } from './collect.js';
import { compare } from './diff.js';
import { installHooks, runHook, uninstallHooks } from './hooks.js';
import { toMarkdown, toText } from './report.js';
import { runCommand } from './spawn.js';
import { lastReceipt, loadSnapshot, prune, saveReceipt, saveSnapshot } from './store.js';

const HELP = `leftbehind: see what changed on your computer outside your project

  leftbehind run -- <command>   Run a command, then show what it left behind
  leftbehind start              Remember how things are now
  leftbehind receipt            Show what changed since "start"
  leftbehind last               Show the latest saved receipt again

  leftbehind install-hook       Give every Claude Code session a receipt
  leftbehind uninstall-hook     Stop doing that

Options for receipt and last:
  --json     Print JSON
  --md       Print Markdown

Examples:
  leftbehind run -- claude
  leftbehind run -- npm install -g some-tool

leftbehind only reads your system. It never undoes anything by itself and never
uses the network.
`;

const useColor = (stream) => Boolean(stream.isTTY) && !process.env.NO_COLOR;

function print(result, flags) {
  if (flags.includes('--json')) process.stdout.write(JSON.stringify(result, null, 2) + '\n');
  else if (flags.includes('--md')) process.stdout.write(toMarkdown(result));
  else process.stdout.write(toText(result, { color: useColor(process.stdout) }));
}

export async function main(argv) {
  const [command, ...rest] = argv;
  const fail = (message) => {
    process.stderr.write(`leftbehind: ${message}\n`);
    return 1;
  };
  try {
    switch (command) {
      case undefined:
      case 'help':
      case '-h':
      case '--help':
        process.stdout.write(HELP);
        return 0;
      case '-v':
      case '--version': {
        const pkg = JSON.parse(await fs.readFile(new URL('../package.json', import.meta.url), 'utf8'));
        process.stdout.write(pkg.version + '\n');
        return 0;
      }
      case 'run': {
        const wrapped = rest[0] === '--' ? rest.slice(1) : rest;
        if (!wrapped.length) return fail('nothing to run. Try: leftbehind run -- claude');
        const before = await takeSnapshot();
        const outcome = await runCommand(wrapped);
        if (outcome.error) {
          fail(outcome.error);
          return outcome.code;
        }
        // The command's exit code always wins, even if the receipt cannot be made.
        try {
          const result = await compare(before, await takeSnapshot());
          await saveReceipt(result);
          await prune();
          process.stderr.write('\n' + toText(result, { color: useColor(process.stderr) }));
        } catch (error) {
          fail(`could not make the receipt: ${error.message}`);
        }
        return outcome.code;
      }
      case 'start':
        await saveSnapshot('manual', await takeSnapshot());
        process.stdout.write('Ready. Run "leftbehind receipt" when you want to see what changed.\n');
        return 0;
      case 'receipt': {
        const before = await loadSnapshot('manual');
        if (!before) return fail('run "leftbehind start" first.');
        const result = await compare(before, await takeSnapshot());
        await saveReceipt(result);
        print(result, rest);
        return 0;
      }
      case 'last': {
        const result = await lastReceipt();
        if (!result) return fail('no receipts yet. Try: leftbehind run -- claude');
        print(result, rest);
        return 0;
      }
      case 'install-hook': {
        const { file } = await installHooks();
        process.stdout.write(`Done. New Claude Code sessions will end with a receipt.\nChanged: ${file}\n`);
        return 0;
      }
      case 'uninstall-hook': {
        const { file, changed } = await uninstallHooks();
        process.stdout.write(changed ? `Removed from ${file}\n` : 'The hook was not installed.\n');
        return 0;
      }
      case 'hook':
        return await runHook(rest[0]);
      default:
        return fail(`unknown command "${command}". Run "leftbehind --help".`);
    }
  } catch (error) {
    return fail(error.message);
  }
}
