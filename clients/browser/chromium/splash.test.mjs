// The web app's start (`app/web/flutter_bootstrap.js`, after caney's bootstrap and splash): asks a host for its list once, by the
// name the page gives, and has the browser fetch the Noise module early when that list says the host proves itself with Noise;
// puts the splash's words in Spanish for a browser whose first language is Spanish; and starts caney with the reason of the two
// pages of Canoa that open no windows.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import vm from 'node:vm';

// Flutter fills the two template lines at build time; here they are empty.
const source = readFileSync(new URL('../../../app/web/flutter_bootstrap.js', import.meta.url), 'utf8')
  .replace('{{flutter_js}}', '')
  .replace('{{flutter_build_config}}', '');

/** A splash element with `attributes`, whose text is `text`. */
function splashOf(attributes, text) {
  const own = new Map(Object.entries(attributes));
  const line = { textContent: text };
  return {
    line,
    get attributes() {
      return [...own].map(([name, value]) => ({ name, value }));
    },
    getAttribute: (name) => (own.has(name) ? own.get(name) : null),
    setAttribute: (name, value) => own.set(name, String(value)),
    querySelector: (selector) => (selector === '.caney-splash-text' ? line : null),
  };
}

/**
 * Runs the script in a page whose `<meta name="host-index">` says `content` (none when null), whose host answers `answers`, whose
 * browser prefers `languages`, at `search`, with or without the extension's bridge.
 */
async function load({ content = null, answers = {}, languages = ['en-US'], search = '', bridge = false, splash = null } = {}) {
  const asked = [];
  const links = [];
  const started = [];
  const meta = content === null ? null : { getAttribute: (name) => (name === 'content' ? content : null) };
  const root = { lang: 'en' };
  const window = {
    fetch: async (url, init) => {
      asked.push([url, { ...init }]);
      const body = answers[url];
      return body === undefined ? { ok: false, text: async () => '' } : { ok: true, text: async () => body };
    },
    caneyStart: (options) => {
      started.push(options);
      return Promise.resolve();
    },
    addEventListener() {},
  };
  if (bridge) window.canoaBridge = {};
  const document = {
    documentElement: root,
    querySelector: (selector) => (selector === 'meta[name="host-index"]' ? meta : null),
    getElementById: (id) => (id === 'caney-splash' ? splash : null),
    createElement: () => ({}),
    head: { appendChild: (link) => links.push(link) },
  };
  const context = {
    window,
    document,
    navigator: { languages, language: languages[0] },
    location: { search },
    URLSearchParams,
    fetch: window.fetch,
    caneyStart: window.caneyStart,
    setTimeout,
  };
  vm.runInNewContext(source, context);
  await new Promise((done) => setImmediate(done));
  await new Promise((done) => setImmediate(done));
  return { asked, links, started, root, window };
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

test('caney starts the engine with the build\'s own files, and the page\'s reason when it opens no windows', async () => {
  const config = { fontFallbackBaseUrl: 'assets/fonts/fallback/', canvasKitBaseUrl: 'canvaskit' };
  const plain = await load();
  assert.equal(plain.started.length, 1);
  assert.deepEqual(Object.keys(plain.started[0]).sort(), ['config', 'monospace', 'viewsReason']);
  assert.deepEqual({ ...plain.started[0].config }, config);
  assert.equal(plain.started[0].viewsReason(), null, 'the app itself: caney decides by the browser');
  const chat = await load({ search: '?mode=chat', bridge: true });
  assert.equal(chat.started[0].viewsReason(), 'frame', 'the chat alone, and the extension\'s side panel');
  const extension = await load({ bridge: true });
  assert.equal(extension.started[0].viewsReason(), 'app', 'the extension\'s full page');
});

const words = {
  'data-text-script': 'Starting…',
  'data-text-slow': 'The app is taking longer than usual to start.',
  'data-text-reload': 'Reload',
  'data-es-text': 'Cargando Canoa…',
  'data-es-text-script': 'Iniciando…',
  'data-es-text-slow': 'La aplicación tarda más de lo normal en iniciarse.',
  'data-es-text-reload': 'Volver a cargar',
};

test('a browser whose first language is Spanish reads the splash in Spanish, words and page', async () => {
  const splash = splashOf(words, 'Loading Canoa…');
  const { root } = await load({ languages: ['es-PR', 'en-US'], splash });
  assert.equal(splash.line.textContent, 'Cargando Canoa…');
  assert.equal(splash.getAttribute('data-text-script'), 'Iniciando…');
  assert.equal(splash.getAttribute('data-text-slow'), 'La aplicación tarda más de lo normal en iniciarse.');
  assert.equal(splash.getAttribute('data-text-reload'), 'Volver a cargar');
  assert.equal(root.lang, 'es');
});

test('any other first language, Spanish further down included, keeps the English', async () => {
  for (const languages of [['en-US', 'es'], ['de'], ['est']]) {
    const splash = splashOf(words, 'Loading Canoa…');
    const { root } = await load({ languages, splash });
    assert.equal(splash.line.textContent, 'Loading Canoa…', languages.join());
    assert.equal(splash.getAttribute('data-text-script'), 'Starting…', languages.join());
    assert.equal(root.lang, 'en', languages.join());
  }
});
