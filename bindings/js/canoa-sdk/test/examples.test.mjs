// The example providers that use the reach (examples/providers/js/reach), run over the stand-in reach.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { FolderCatalog, GitLogTab } from '../../../../examples/providers/js/reach/reach_ui.js';
import { FileNotFoundError, env } from '../src/index.js';
import { withFake } from './support/helpers.mjs';
import { startServer } from './support/loopback.mjs';

const request = (/** @type {object} */ fields) => ({ kind: 'skills', label: 'x', fields: JSON.stringify(fields) });
const handle = () => ({ destroy() {} });

test('the folder catalog reads a file of the environment and falls back to its mirror', async () => {
  const server = await startServer();
  try {
    withFake({ places: { here: 'posix', box: 'posix' }, default: 'box' }, (fake) => {
      const generator = new FolderCatalog();
      env().path('/catalog.json').writeText('{"skills":[]}');
      assert.equal(generator.generate(request({ path: '/catalog.json' }), handle(), handle(), /** @type {any} */ (fake)), '{"skills":[]}');
      assert.equal(generator.generate(request({ path: '/gone.json', mirror: `${server.url}/hello` }), handle(), handle(), /** @type {any} */ (fake)), 'hello');
      assert.throws(
        () => generator.generate(request({ path: '/gone.json' }), handle(), handle(), /** @type {any} */ (fake)),
        (e) => e instanceof FileNotFoundError && /no mirror is named/.test(e.message),
      );
      assert.throws(() => generator.generate(request({ path: '/gone.json', mirror: `${server.url}/missing` }), handle(), handle(), /** @type {any} */ (fake)), /answered 404/);
    });
  } finally {
    server.close();
  }
});

test('the git log tab runs git on this machine through the host', () => {
  withFake({ places: { here: 'posix' } }, (fake) => {
    const lines = new GitLogTab().tail({ lines: 5 }, /** @type {any} */ (fake));
    assert.equal(typeof lines, 'string');
    assert.ok(lines.length > 0);
  });
});
