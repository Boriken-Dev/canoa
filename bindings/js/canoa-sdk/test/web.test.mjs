// The parts of the web platform the SDK brings to an engine that lacks them, each checked against Node's own: `URL` and
// `URLSearchParams`, DEFLATE decoding, `Headers`, and the timers that run while a call waits.
import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';
import { test } from 'node:test';
import zlib from 'node:zlib';

import { Headers, ValueError, sleep } from '../src/index.js';
import { decodeBody, inflateGzip, inflateRaw, inflateZlib } from '../src/inflate.js';
import { clearTimeout, dropTimers, runDue, setInterval, setTimeout } from '../src/timers.js';
import { URL as SdkUrl, URLSearchParams as SdkParams } from '../src/url.js';

const URLS = [
  'http://example.org',
  'https://user:pa%20ss@Example.ORG:8443/a/b/../c/./d.txt?x=1&y=a b#frag ment',
  'http://example.org:80/',
  'https://example.org:443/x',
  'http://example.org:81/x',
  'https://example.org/a//b',
  'https://example.org/%7Euser/ä?ü=ö',
  'HTTP://EXAMPLE.org/Path',
  'http://[::1]:3000/x',
  'http://127.0.0.1:9/a?b',
  'https://example.org/a b?c d#e f',
  'file:///C:/x/y.txt',
  'mailto:me@example.org?subject=hi',
  'ws://example.org/socket',
  'https://example.org/?',
  'https://example.org/#',
  'https://example.org\\a\\b',
];

for (const text of URLS) {
  test(`URL parses ${JSON.stringify(text)} as the standard does`, () => {
    const mine = new SdkUrl(text);
    const theirs = new URL(text);
    for (const key of ['href', 'protocol', 'username', 'password', 'host', 'hostname', 'port', 'pathname', 'search', 'hash', 'origin']) {
      assert.equal(/** @type {any} */ (mine)[key], /** @type {any} */ (theirs)[key], key);
    }
  });
}

const RELATIVE = [
  ['https://example.org/a/b/c?q#f', 'd'],
  ['https://example.org/a/b/c?q#f', '../d'],
  ['https://example.org/a/b/c?q#f', '/d?x'],
  ['https://example.org/a/b/c?q#f', '?z'],
  ['https://example.org/a/b/c?q#f', '#g'],
  ['https://example.org/a/b/c?q#f', ''],
  ['https://example.org/a/b/c?q#f', '//other.org/p'],
  ['https://example.org/a/b/', './x/../y'],
  ['http://example.org/a/b', 'https://elsewhere.org/z'],
  ['http://example.org:8080/a/b', 'c'],
  ['http://user:pw@example.org/a', 'b'],
];

for (const [base, relative] of RELATIVE) {
  test(`URL resolves ${JSON.stringify(relative)} against ${JSON.stringify(base)}`, () => {
    assert.equal(new SdkUrl(relative, base).href, new URL(relative, base).href);
  });
}

test('URL refuses what is not an address, and canParse says so', () => {
  assert.throws(() => new SdkUrl('not a url'), TypeError);
  assert.throws(() => new SdkUrl('http://'), TypeError);
  assert.throws(() => new SdkUrl('http://example.org:99999/'), TypeError);
  assert.throws(() => new SdkUrl('/x'), TypeError);
  assert.equal(SdkUrl.canParse('/x', 'http://example.org'), true);
  assert.equal(SdkUrl.canParse('/x'), false);
});

test('URL setters and searchParams stay in step', () => {
  const url = new SdkUrl('https://example.org/p?a=1');
  url.searchParams.append('b', '2 3');
  assert.equal(url.search, '?a=1&b=2+3');
  url.search = '?c=4';
  assert.equal(url.searchParams.get('c'), '4');
  assert.equal(url.searchParams.has('a'), false);
  url.hash = 'top';
  url.pathname = '/x y/../z';
  assert.equal(url.href, 'https://example.org/z?c=4#top');
  assert.equal(JSON.stringify({ url }), '{"url":"https://example.org/z?c=4#top"}');
});

test('URLSearchParams reads and writes the form encoding', () => {
  for (const text of ['a=1&b=2&a=3', 'a=%C3%A9+b&c', '?x=1', '', 'k=v%20w&k=%zz']) {
    assert.equal(new SdkParams(text).toString(), new URLSearchParams(text).toString(), text);
    assert.deepEqual([...new SdkParams(text)], [...new URLSearchParams(text)], text);
  }
  const params = new SdkParams({ q: 'a b&c', n: '1' });
  params.append('q', 'é');
  assert.equal(params.toString(), new URLSearchParams([['q', 'a b&c'], ['n', '1'], ['q', 'é']]).toString());
  assert.deepEqual(params.getAll('q'), ['a b&c', 'é']);
  params.set('q', 'only');
  params.delete('n');
  assert.equal(params.toString(), 'q=only');
  assert.equal(params.size, 1);
});

const SAMPLES = {
  empty: Buffer.alloc(0),
  short: Buffer.from('hello hello hello hello'),
  text: Buffer.from('The quick brown fox jumps over the lazy dog. '.repeat(500)),
  random: randomBytes(70_000),
  zeros: Buffer.alloc(200_000),
  mixed: Buffer.concat([randomBytes(3000), Buffer.from('abc'.repeat(10_000)), randomBytes(500)]),
};

for (const [name, data] of Object.entries(SAMPLES)) {
  test(`inflate decodes ${name} data in gzip, zlib and raw forms, at each level`, () => {
    for (const level of [0, 1, 6, 9]) {
      assert.deepEqual(Buffer.from(inflateGzip(zlib.gzipSync(data, { level }))), data, `gzip ${level}`);
      assert.deepEqual(Buffer.from(inflateZlib(zlib.deflateSync(data, { level }))), data, `zlib ${level}`);
      assert.deepEqual(Buffer.from(inflateRaw(zlib.deflateRawSync(data, { level })).data), data, `raw ${level}`);
    }
    assert.deepEqual(Buffer.from(inflateRaw(zlib.deflateRawSync(data, { strategy: zlib.constants.Z_FIXED })).data), data, 'fixed codes');
  });
}

test('gzip members one after another are joined, and a bad stream is a ValueError', () => {
  const joined = Buffer.concat([zlib.gzipSync('one,'), zlib.gzipSync('two')]);
  assert.equal(Buffer.from(inflateGzip(joined)).toString(), 'one,two');
  assert.throws(() => inflateGzip(Buffer.from('not gzip')), ValueError);
  assert.throws(() => inflateGzip(zlib.gzipSync('hello').subarray(0, 14)), ValueError);
  assert.throws(() => inflateZlib(Buffer.from([1, 2, 3])), ValueError);
});

test('decodeBody names the codings it knows and leaves the others', () => {
  const body = Buffer.from('payload');
  assert.equal(Buffer.from(/** @type {Uint8Array} */ (decodeBody('gzip', zlib.gzipSync(body)))).toString(), 'payload');
  assert.equal(Buffer.from(/** @type {Uint8Array} */ (decodeBody('x-gzip', zlib.gzipSync(body)))).toString(), 'payload');
  assert.equal(Buffer.from(/** @type {Uint8Array} */ (decodeBody('Deflate', zlib.deflateSync(body)))).toString(), 'payload');
  assert.equal(Buffer.from(/** @type {Uint8Array} */ (decodeBody('deflate', zlib.deflateRawSync(body)))).toString(), 'payload');
  assert.equal(decodeBody('identity', body), body);
  assert.equal(decodeBody('br', body), null);
});

test('Headers are case-insensitive, join what is added twice and iterate sorted', () => {
  const headers = new Headers({ 'Content-Type': 'text/plain', 'X-A': '1' });
  headers.append('x-a', '2');
  headers.append('Set-Cookie', 'a=1');
  headers.append('set-cookie', 'b=2');
  assert.equal(headers.get('CONTENT-TYPE'), 'text/plain');
  assert.equal(headers.get('x-a'), '1, 2');
  assert.deepEqual(headers.getSetCookie(), ['a=1', 'b=2']);
  assert.deepEqual([...headers.keys()], ['content-type', 'set-cookie', 'x-a']);
  headers.set('X-A', 'only');
  assert.equal(headers.get('x-a'), 'only');
  headers.delete('content-type');
  assert.equal(headers.has('Content-Type'), false);
  assert.deepEqual(headers.toPairs().map((p) => p.name), ['X-A', 'Set-Cookie', 'set-cookie']);
  assert.throws(() => headers.append('bad name', 'x'), TypeError);
  assert.throws(() => headers.append('x', 'a\r\nb'), TypeError);
  assert.equal(new Headers(headers).get('x-a'), 'only');
  assert.equal(new Headers([['a', 'b']]).get('a'), 'b');
});

test('timers run while a call waits, and the ones not due when it returns are dropped', () => {
  dropTimers();
  /** @type {string[]} */
  const log = [];
  setTimeout(() => log.push('later'), 60);
  setTimeout(() => log.push('soon'), 5);
  const never = setTimeout(() => log.push('cleared'), 5);
  clearTimeout(never);
  const started = Date.now();
  sleep(120);
  assert.ok(Date.now() - started >= 100);
  assert.deepEqual(log, ['soon', 'later']);
  let ticks = 0;
  const every = setInterval(() => {
    ticks += 1;
    if (ticks === 3) clearTimeout(every);
  }, 10);
  sleep(100);
  assert.equal(ticks, 3);
  setTimeout(() => log.push('dropped'), 10_000);
  assert.equal(runDue(), 0);
  dropTimers();
  sleep(5);
  assert.equal(log.includes('dropped'), false);
  assert.throws(() => setTimeout(/** @type {any} */ ('code')), TypeError);
});
