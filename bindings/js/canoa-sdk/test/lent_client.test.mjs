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
    destroy() {
      destroyed = true;
    },
  };
}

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
