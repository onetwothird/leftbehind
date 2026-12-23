import assert from 'node:assert/strict';
import { test } from 'node:test';
import { clean, redact } from '../src/text.js';

test('hides values that look like secrets', () => {
  const secrets = [
    ['export OPENAI_API_KEY=abc123', 'abc123'],
    ['  "password": "hunter2"', 'hunter2'],
    ['token = short', 'short'],
    ['Authorization: Bearer xyz', 'xyz'],
    ['url = https://me:pa55@example.com/x', 'pa55'],
    ['run ghp_abcdefghij1234567890', 'ghp_abc'],
    ['value 9f8e7d6c5b4a39281706f5e4d3c2b1a0', '9f8e7d6c'],
  ];
  for (const [line, secret] of secrets) {
    const out = redact(line);
    assert.ok(!out.includes(secret), `${line} -> ${out}`);
    assert.match(out, /\[hidden\]/);
  }
});

test('leaves ordinary lines readable', () => {
  assert.equal(redact('export PATH="$HOME/.bun/bin:$PATH"'), 'export PATH="$HOME/.bun/bin:$PATH"');
  assert.equal(redact('  hooksPath = C:/tools/hooks'), 'hooksPath = C:/tools/hooks');
  assert.equal(redact('helper = manager'), 'helper = manager');
});

test('removes terminal control codes', () => {
  assert.equal(clean('a\u001b[2Jb\nc'), 'a [2Jb c');
});
