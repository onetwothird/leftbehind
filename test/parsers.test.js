import assert from 'node:assert/strict';
import { test } from 'node:test';
import { parseLsof, parseNetstat, parseReg, parseSs, parseTasks } from '../src/collect.js';

test('reads netstat, in any language, and spots open ports', () => {
  const output = [
    '  Proto  Local Address          Foreign Address        State           PID',
    '  TCP    127.0.0.1:3000         0.0.0.0:0              LISTENING       10',
    '  TCP    0.0.0.0:8080           0.0.0.0:0              ABH\u00d6REN         11',
    '  TCP    [::]:8080              [::]:0                 LISTENING       11',
    '  TCP    [::1]:3000             [::]:0                 LISTENING       10',
    '  TCP    127.0.0.1:5000         127.0.0.1:60000        ESTABLISHED     12',
    '  TCP    0.0.0.0:65000          0.0.0.0:0              LISTENING       13',
  ].join('\r\n');
  assert.deepEqual(parseNetstat(output, new Map([['10', 'node.exe'], ['11', 'py.exe']])), {
    'node.exe on port 3000': { open: false, pid: 10 },
    'py.exe on port 8080': { open: true, pid: 11 },
  });
});

test('reads lsof and ss', () => {
  const lsof = 'COMMAND PID USER FD TYPE DEVICE SIZE/OFF NODE NAME\nnode 42 me 20u IPv6 0x1 0t0 TCP *:3000 (LISTEN)\nredis 43 me 6u IPv4 0x2 0t0 TCP 127.0.0.1:6379 (LISTEN)\n';
  assert.deepEqual(parseLsof(lsof), {
    'node on port 3000': { open: true, pid: 42 },
    'redis on port 6379': { open: false, pid: 43 },
  });
  const ss = 'LISTEN 0 511 *:3000 *:* users:(("node",pid=42,fd=20))\nLISTEN 0 128 127.0.0.1:631 0.0.0.0:*\n';
  assert.deepEqual(parseSs(ss), {
    'node on port 3000': { open: true, pid: 42 },
    'unknown program on port 631': { open: false, pid: null },
  });
});

test('reads registry values, including names with spaces and empty values', () => {
  const rows = parseReg('\r\nHKEY_CURRENT_USER\\X\r\n    My App    REG_SZ    "C:\\a b\\c.exe" --x\r\n    Empty    REG_SZ    \r\n\r\n');
  assert.deepEqual(rows.slice(1).map((row) => [row.name, row.value]), [['My App', '"C:\\a b\\c.exe" --x'], ['Empty', '']]);
});

test('lists scheduled tasks except the ones Windows brings', () => {
  const output = '"\\Updater","1/1/2027","Ready"\r\n"\\Microsoft\\Windows\\X","N/A","Ready"\r\n';
  assert.deepEqual(parseTasks(output), { '\\Updater': '' });
});
