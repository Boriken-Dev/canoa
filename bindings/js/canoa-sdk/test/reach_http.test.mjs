// HTTP through the host: the SDK's client over the stand-in reach and a loopback server (both in worker threads, since the SDK blocks
// the thread it runs on).
import assert from 'node:assert/strict';
import { after, before, test } from 'node:test';

import {
  AbortController,
  ConnectionError,
  OSError,
  TimeoutError,
  TlsError,
  ValueError,
  fetch,
  http,
} from '../src/index.js';
import { withFake } from './support/helpers.mjs';
import { startServer } from './support/loopback.mjs';

/** @type {{ url: string, close: () => void }} */
let server;
before(async () => {
  server = await startServer();
});
after(() => server.close());

const reach = (/** @type {(fake: any) => unknown} */ body) => withFake({ places: { here: 'posix' } }, body);

test('a GET of a body that fits comes back through the host\'s fetch, with its headers and no redirect or decoding asked of the host', () => {
  reach((fake) => {
    const reply = http.get(`${server.url}/hello`, { headers: { 'X-Probe': '42' } });
    assert.equal(reply.status, 200);
    assert.equal(reply.statusText, 'OK');
    assert.equal(reply.text(), 'hello');
    assert.equal(reply.headers.get('X-SEEN'), '42');
    assert.equal(reply.url, `${server.url}/hello`);
    assert.equal(reply.ok, true);
    assert.deepEqual(fake.log().calls, ['fetch']);
    const { request } = fake.log().requests[0];
    assert.equal(request.method, 'GET');
    assert.equal(request.max_redirects, 0);
    assert.equal(request.decode, false);
    assert.equal(request.max_reply_bytes, 8 * 1024 * 1024);
    assert.equal(fake.log().requests[0].headers['X-Probe'], '42');
  });
});

test('a POST sends its bytes and their length, and json and form bodies set their type', () => {
  reach((fake) => {
    const reply = http.post(`${server.url}/echo`, JSON.stringify({ k: 'v' }), { headers: { 'Content-Type': 'application/json' } });
    assert.equal(reply.status, 201);
    assert.deepEqual(reply.json(), { path: '/echo', length: 9, text: '{"k":"v"}', type: 'application/json' });
    const sent = fake.log().requests[0].request;
    assert.equal(sent.body_length, 9);
    assert.equal(http.request('POST', `${server.url}/echo`, { json: { a: 1 } }).json().type, 'application/json');
    assert.equal(http.request('POST', `${server.url}/echo`, { body: new URLSearchParams({ a: '1 2' }) }).json().text, 'a=1+2');
  });
});

test('a body that is not in memory goes through begin, chunked or with a length, and a reply is read as it comes', () => {
  reach((fake) => {
    const pieces = [new TextEncoder().encode('one,'), new TextEncoder().encode('two,'), new TextEncoder().encode('three')];
    const reply = http.request('POST', `${server.url}/stream`, { body: pieces });
    assert.equal(reply.json().text, 'one,two,three');
    assert.equal(fake.log().requests[0].request.body_length, undefined);
    const sized = http.request('POST', `${server.url}/stream`, { body: pieces, bodyLength: 13 });
    assert.equal(sized.json().length, 13);
    const streamed = http.get(`${server.url}/hello`, { stream: true });
    assert.equal(new TextDecoder().decode(streamed.read(2)), 'he');
    assert.equal(new TextDecoder().decode(streamed.read()), 'llo');
    assert.equal(streamed.read(5).length, 0);
    streamed.close();
    const chunks = [...http.get(`${server.url}/slow`, { stream: true })].map((c) => new TextDecoder().decode(c)).join('');
    assert.equal(chunks, '0123456789');
    assert.deepEqual(fake.log().calls.filter((c) => c === 'begin').length, 4);
    assert.equal(fake.handles(), 0, 'every exchange is let go');
  });
});

test('open writes a request body as it goes', () => {
  reach((fake) => {
    const exchange = http.open('POST', `${server.url}/echo`);
    exchange.write('par');
    exchange.write(new TextEncoder().encode('ts'));
    const reply = exchange.finish();
    assert.equal(reply.status, 201);
    assert.equal(reply.json().text, 'parts');
    reply.close();
    assert.throws(() => exchange.write('late'), ValueError);
    const cancelled = http.open('GET', `${server.url}/hello`);
    cancelled.cancel();
    assert.equal(fake.handles(), 0);
  });
});

test('a gzip or deflate reply is decoded by the client, not the host', () => {
  reach((fake) => {
    const expected = 'zipped '.repeat(50);
    assert.equal(http.get(`${server.url}/encoded`).text(), expected);
    assert.equal(http.get(`${server.url}/encoded?deflate`).text(), expected);
    assert.equal(http.get(`${server.url}/encoded?raw`).text(), expected);
    assert.equal(fake.log().requests[0].request.decode, false);
    assert.equal(fake.log().requests[0].headers['Accept-Encoding'], 'gzip, deflate');
    assert.equal(http.get(`${server.url}/encoded`, { stream: true }).text(), expected);
    const raw = http.get(`${server.url}/encoded`, { decode: false, headers: { 'accept-encoding': 'gzip' } });
    assert.equal(raw.headers.get('content-encoding'), 'gzip');
    assert.equal(raw.body[0], 0x1f);
    assert.equal(fake.log().requests[4].headers['accept-encoding'], 'gzip');
  });
});

test('the client owns redirects, and an error status is a reply', () => {
  reach((fake) => {
    const reply = http.get(`${server.url}/redirect`);
    assert.equal(reply.text(), 'hello');
    assert.equal(reply.url, `${server.url}/hello`);
    assert.equal(reply.redirected, true);
    const missing = http.get(`${server.url}/missing`);
    assert.equal(missing.status, 404);
    assert.equal(missing.ok, false);
    assert.equal(missing.text(), 'nothing here');
    assert.deepEqual(fake.log().requests.map((r) => r.request.url), [`${server.url}/redirect`, `${server.url}/hello`, `${server.url}/missing`]);
    assert.equal(http.get(`${server.url}/redirect`, { redirects: 0 }).status, 302);
    assert.equal(http.request('POST', `${server.url}/post-redirect`, { body: 'x' }).status, 307, 'a POST is not followed');
    assert.throws(() => http.get(`${server.url}/loop`), (e) => e instanceof ConnectionError && /too many redirects/.test(e.message));
    assert.throws(() => http.get(`${server.url}/loop`, { redirects: 2 }), ConnectionError);
  });
});

test('credentials are dropped on a hop that changes the host', () => {
  reach((fake) => {
    const same = http.get(`${server.url}/see`, { headers: { Authorization: 'Bearer k', Cookie: 'a=b' } });
    assert.deepEqual(same.json(), { authorization: 'Bearer k', cookie: 'a=b' });
    const away = http.get(`${server.url}/away`, { headers: { Authorization: 'Bearer k', Cookie: 'a=b', 'X-Kept': 'yes' } });
    assert.deepEqual(away.json(), { authorization: null, cookie: null });
    const last = fake.log().requests.at(-1);
    assert.equal(last.headers['X-Kept'], 'yes');
    const basic = http.get(`${server.url}/see`, { auth: { username: 'me', password: 'pw' } });
    assert.equal(basic.json().authorization, `Basic ${Buffer.from('me:pw').toString('base64')}`);
  });
});

test('a reply longer than the client holds is a file-too-big error, and a stream has no limit', () => {
  reach(() => {
    assert.throws(() => http.get(`${server.url}/big`), (e) => e instanceof OSError && e.code === 'EFBIG');
    assert.equal(http.get(`${server.url}/big`, { stream: true }).read().length, 9 * 1024 * 1024);
    assert.equal(http.get(`${server.url}/big`, { maxReplyBytes: 10 * 1024 * 1024 }).body.length, 9 * 1024 * 1024);
  });
});

for (const [word, expected] of /** @type {[string, Function][]} */ ([
  ['timeout', TimeoutError],
  ['connect', ConnectionError],
  ['route', ConnectionError],
  ['tls', TlsError],
  ['invalid', OSError],
])) {
  test(`a request the host fails with ${word} is ${expected.name}, with no address in it`, async () => {
    const { BadValue } = await import('guatiao');
    reach((fake) => {
      const refuse = () => {
        throw new BadValue(`${word}: the host could not`);
      };
      fake.fetch = refuse;
      fake.begin = refuse;
      assert.throws(() => http.get(`${server.url}/hello`), (e) => e instanceof expected && !String(e.message).includes('127.0.0.1'));
      assert.throws(() => http.get(`${server.url}/hello`, { stream: true }), expected);
    });
  });
}

test('a request the contract refuses is refused before the reach is asked', () => {
  reach((fake) => {
    assert.throws(() => http.get('ftp://example.org/'), ValueError);
    assert.throws(() => http.get('http://user:pw@example.org/'), ValueError);
    assert.throws(() => http.get('not a url'), ValueError);
    assert.throws(() => http.request('', 'http://example.org/'), ValueError);
    assert.deepEqual(fake.log().requests, []);
  });
});

test('timeouts and the deadline go to the host in milliseconds', () => {
  reach((fake) => {
    http.get(`${server.url}/hello`, { timeout: [2, 5], deadline: 30 });
    http.get(`${server.url}/hello`, { timeout: 3 });
    const [a, b] = fake.log().requests.map((r) => r.request);
    assert.deepEqual([a.connect_timeout_ms, a.read_timeout_ms, a.deadline_ms], [2000, 5000, 30000]);
    assert.deepEqual([b.connect_timeout_ms, b.read_timeout_ms, b.deadline_ms], [3000, 3000, undefined]);
  });
});

test("fetch is the standard's shape over the same client: settled promises, a Response, a TypeError with a cause on failure", async () => {
  // The calls are made while the reach is current, as a slot makes them; the settled promises are awaited after.
  const made = reach((fake) => {
    const controller = new AbortController();
    controller.abort();
    const hello = fetch(`${server.url}/hello`, { headers: { 'x-probe': '9' } });
    const posted = fetch(`${server.url}/echo`, { method: 'POST', body: 'abc' });
    const missing = fetch(`${server.url}/missing`);
    const manual = fetch(`${server.url}/redirect`, { redirect: 'manual' });
    const refused = fetch(`${server.url}/redirect`, { redirect: 'error' });
    const aborted = fetch(`${server.url}/hello`, { signal: controller.signal });
    fake.fetch = () => {
      throw new Error('plain');
    };
    const failed = fetch(`${server.url}/hello`);
    return { hello, posted, missing, manual, refused, aborted, failed };
  });
  const response = await made.hello;
  assert.equal(response.status, 200);
  assert.equal(response.ok, true);
  assert.equal(response.headers.get('x-seen'), '9');
  assert.equal(await response.text(), 'hello');
  await assert.rejects(response.text(), TypeError);
  const posted = await made.posted;
  assert.equal(posted.status, 201);
  const json = await posted.json();
  assert.deepEqual([json.text, json.type], ['abc', 'text/plain;charset=UTF-8']);
  assert.equal((await made.missing).status, 404);
  assert.equal((await made.manual).status, 302);
  await assert.rejects(made.refused, TypeError);
  await assert.rejects(made.aborted, (e) => e.name === 'AbortError');
  await assert.rejects(made.failed, (e) => e instanceof TypeError && e.cause instanceof Error);
});
