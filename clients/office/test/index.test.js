import assert from 'node:assert/strict';
import test from 'node:test';

import { parseIndex } from '../taskpane/launch.js';

test('the list is read as the configuration file it is: values, tables and arrays of tables', () => {
  const list = parseIndex(
    [
      '# a comment',
      'peer = "sha256:aa"   # after a value',
      "method = 'noise'",
      'admit = "/office/admit"',
      'port = 7_800',
      'ready = true',
      String.raw`quoted = "a \"b\" \\ \n é \U0001F6F6"`,
      'both = ["x", "y,z", [1, 2]]',
      '',
      '[[entries]]',
      'name = "claude"',
      'missing = ["claude"]',
      '',
      '[[entries]]',
      'name = "@control"',
      '',
      '[web]',
      'listen = "127.0.0.1:7800"',
    ].join('\n'),
  );
  assert.deepEqual(list, {
    peer: 'sha256:aa',
    method: 'noise',
    admit: '/office/admit',
    port: 7800,
    ready: true,
    quoted: 'a "b" \\ \n é \u{1F6F6}',
    both: ['x', 'y,z', [1, 2]],
    entries: [{ name: 'claude', missing: ['claude'] }, { name: '@control' }],
    web: { listen: '127.0.0.1:7800' },
  });
});

test('a list written with CRLF lines is read the same', () => {
  const list = parseIndex('admit = "/office/admit"\r\nlauncher = "/office/launch"\r\n');
  assert.deepEqual(list, { admit: '/office/admit', launcher: '/office/launch' });
});

test('a line the reader does not know is left out, and nothing throws', () => {
  const triple = '"'.repeat(3);
  const list = parseIndex(
    [
      'a = 1',
      `text = ${triple}`,
      'name = "inside"',
      triple,
      'b = { c = 1 }',
      'when = 1979-05-27',
      'broken = "unterminated',
      String.raw`bad = "\q"`,
      '__proto__ = "x"',
      'z = 2',
    ].join('\n'),
  );
  assert.deepEqual(list, { a: 1, z: 2 });
  assert.equal(Object.getPrototypeOf(list), Object.prototype);
  for (const text of ['', '\n\n', '[', '[[', 'x', '= 1', null, undefined]) {
    assert.doesNotThrow(() => parseIndex(text), String(text));
  }
});

test('what the host writes for a title with quotes and non-ASCII letters reads back', () => {
  // The Rust side writes this with the `toml` crate (`web/index.rs` tests the other direction).
  const list = parseIndex('[[entries]]\nname = "a"\ntitle = "A \\"quoted\\" title, with é"\n');
  assert.deepEqual(list.entries, [{ name: 'a', title: 'A "quoted" title, with é' }]);
});
