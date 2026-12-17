// The web app's loading script (`app/web/splash.js`) asks a host for its list once, by the name the page gives, and has the
// browser fetch the Noise module early when that list says the host proves itself with Noise.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import vm from 'node:vm';

const source = readFileSync(new URL('../../../app/web/splash.js', import.meta.url), 'utf8');

/** Runs the script in a page whose `<meta name="host-index">` says `content` (none when null) and whose host answers `answers`. */
async function load({ content, answers }) {
  const asked = [];
  const links = [];
  const meta = content === null ? null : { getAttribute: (name) => (name === 'content' ? content : null) };
  const window = {
    fetch: async (url, init) => {
      asked.push([url, { ...init }]);
      const body = answers[url];
      return body === undefined
        ? { ok: false, text: async () => '' }
        : { ok: true, text: async () => body };
    },
    addEventListener() {},
  };
  const document = {
    querySelector: (selector) => (selector === 'meta[name="host-index"]' ? meta : null),
    getElementById: () => null,
    createElement: () => ({}),
    head: { appendChild: (link) => links.push(link) },
  };
  vm.runInNewContext(source, { window, document, navigator: {}, fetch: window.fetch, setTimeout });
  await new Promise((done) => setImmediate(done));
  await new Promise((done) => setImmediate(done));
  return { asked, links };
}

const entries = '\n[[entries]]\nname = "claude"\nkind = "agent"\nurl = "ws://127.0.0.1:7801"\n';

test('a host that proves itself with Noise has its module and WebAssembly asked for early', async () => {
  const { asked, links } = await load({ content: 'canoa.cfg', answers: { 'canoa.cfg': `peer = "sha256:aa"\nmethod = "noise"\n${entries}` } });
  assert.deepEqual(asked, [['canoa.cfg', { cache: 'no-store' }]]);
  assert.deepEqual(
    links.map((link) => [link.rel, link.href, link.as]),
    [
      ['modulepreload', 'noise/canoa_noise.js', undefined],
      ['preload', 'noise/canoa_noise_bg.wasm', 'fetch'],
    ],
  );
});

test('the page names the file, so a brand that names its configuration file differently is asked by that name', async () => {
  const { asked, links } = await load({ content: 'agents.cfg', answers: { 'agents.cfg': 'method = "noise"\n' } });
  assert.deepEqual(asked, [['agents.cfg', { cache: 'no-store' }]]);
  assert.equal(links.length, 2);
});

test('another method, a method that is only inside an entry, a JSON answer, no answer and no name ask for nothing', async () => {
  for (const [name, body] of [
    ['webcrypto', 'peer = "sha256:aa"\nmethod = "webcrypto"\n'],
    ['inside an entry', `peer = "sha256:aa"\n${entries}method = "noise"\n`],
    ['JSON', '{"peer": "sha256:aa", "method": "noise", "entries": []}'],
    ['HTML', '<!doctype html><title>Canoa</title>'],
  ]) {
    const { links } = await load({ content: 'canoa.cfg', answers: { 'canoa.cfg': body } });
    assert.equal(links.length, 0, name);
  }
  assert.equal((await load({ content: 'canoa.cfg', answers: {} })).links.length, 0, 'a dev server has no list');
  const none = await load({ content: null, answers: { 'canoa.cfg': 'method = "noise"\n' } });
  assert.deepEqual(none.asked, [], 'a page that names no list asks for none');
});
