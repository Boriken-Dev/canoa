// LentClient over a stand-in `lent_http`: bytes go out as they are and come back with their content type.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { LentClient, Multipart } from '../src/index.js';

/** @returns {any} */
function standIn() {
  const asked = [];
  let destroyed = false;
  return {
    asked,
    get destroyed() {
      return destroyed;
    },
    request(request) {
      asked.push(request);
      if (request.path === '/audio/speech') return { status: 200, body: new Uint8Array([0, 255, 1]), content_type: 'audio/pcm' };
      if (request.path === '/gone') return { status: 404, body: new TextEncoder().encode('nope') };
      return { status: 200, body: new TextEncoder().encode('{"data":["é"]}'), content_type: 'application/json; charset=utf-8' };
    },
    stream(request) {
      asked.push(request);
      return body([new Uint8Array([0, 255]), new Uint8Array([1])], request.path === '/breaks' ? 2 : null);
    },
    destroy() {
      destroyed = true;
    },
  };
}

/** A `LentBody`: the head, then a chunk at a time, and the end as a chunk with no data; it throws once `failAfter` chunks went. */
function body(chunks, failAfter) {
  const left = [...chunks];
  let given = 0;
  return {
    stopped: false,
    destroyed: false,
    head: () => ({ status: 200, content_type: 'audio/pcm', headers: [{ name: 'x-a', value: 'b' }] }),
    next() {
      if (failAfter !== null && given >= failAfter) throw new Error('the connection broke');
      given += 1;
      return left.length > 0 ? { data: left.shift() } : {};
    },
    stop() {
      this.stopped = true;
    },
    destroy() {
      this.destroyed = true;
    },
  };
}

test('a lent stream gives the head at once and the body a chunk at a time, in either kind of loop', async () => {
  const http = standIn();
  const client = new LentClient(http);

  const answer = client.streamJson('/audio/speech', { input: 'hi' }, { maxBytes: 9 });
  assert.deepEqual([answer.status, answer.contentType, answer.ok], [200, 'audio/pcm', true]);
  assert.deepEqual(answer.headers, [['x-a', 'b']]);
  assert.deepEqual([...answer.next()], [0, 255]);
  assert.deepEqual([...answer.read()], [1]);
  assert.equal(answer.next(), null);
  assert.equal(http.asked[0].max_bytes, 9);
  assert.equal(new TextDecoder().decode(http.asked[0].body), '{"input":"hi"}');

  const seen = [];
  for await (const chunk of client.stream('GET', '/audio/speech')) seen.push([...chunk]);
  assert.deepEqual(seen, [[0, 255], [1]]);

  // Leaving a loop early stops the body and frees it; a break in the body throws after the chunks that came.
  const early = client.stream('GET', '/audio/speech');
  for (const _chunk of early) break;
  assert.equal(early.next(), null);
  const got = [];
  assert.throws(() => {
    for (const chunk of client.stream('GET', '/breaks')) got.push([...chunk]);
  }, /the connection broke/);
  assert.deepEqual(got, [[0, 255], [1]]);
});

test('a lent client posts bytes and reads them back with their content type', () => {
  const http = standIn();
  const client = new LentClient(http);

  const sound = client.postJson('/audio/speech', { input: 'hi' });
  assert.deepEqual([...sound.body], [0, 255, 1]);
  assert.equal(sound.contentType, 'audio/pcm');
  assert.ok(sound.ok);
  assert.equal(new TextDecoder().decode(http.asked[0].body), '{"input":"hi"}');

  const form = new Multipart('B').text('model', 'm').file('file', 'a"b.wav', 'audio/wav', new Uint8Array([0, 255, 82]));
  client.postMultipart('/audio/transcriptions', form);
  const asked = http.asked[1];
  assert.deepEqual(asked.headers, [{ name: 'content-type', value: 'multipart/form-data; boundary=B' }]);
  assert.ok(asked.body instanceof Uint8Array);
  const head = 'Content-Disposition: form-data; name="model"\r\n\r\nm\r\n';
  assert.ok(new TextDecoder('latin1').decode(asked.body).includes(head));
  assert.ok(new TextDecoder('latin1').decode(asked.body).includes('filename="a\\"b.wav"\r\nContent-Type: audio/wav\r\n\r\n\u0000\u00ffR\r\n--B--\r\n'));

  client.postBytes('/raw', 'application/octet-stream', new Uint8Array([1, 2]), { maxBytes: 10 });
  assert.deepEqual([...http.asked[2].body], [1, 2]);
  assert.equal(http.asked[2].max_bytes, 10);

  assert.deepEqual(client.get('/models').json(), { data: ['é'] });
  const missing = client.get('/gone');
  assert.ok(!missing.ok);
  assert.equal(missing.text(), 'nope');
  assert.throws(() => missing.raiseForStatus());
  client.close();
  assert.ok(http.destroyed);
});
