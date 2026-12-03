// A loopback HTTP server for the SDK's tests, in a worker thread (the test's own thread blocks while the SDK works, so a server on it
// could not answer). `startServer()` answers its address.
import http from 'node:http';
import { Worker, isMainThread, parentPort } from 'node:worker_threads';
import zlib from 'node:zlib';

if (!isMainThread) {
  const reply = (response, status, body, headers = {}) => {
    response.writeHead(status, { 'Content-Length': Buffer.byteLength(body), ...headers });
    response.end(body);
  };
  const server = http.createServer((request, response) => {
    const chunks = [];
    request.on('data', (c) => chunks.push(c));
    request.on('end', () => {
      const body = Buffer.concat(chunks);
      const [route, query] = request.url.split('?');
      if (route === '/hello') reply(response, 200, 'hello', { 'Content-Type': 'text/plain', 'X-Seen': request.headers['x-probe'] ?? '' });
      else if (route === '/encoded') {
        const accept = request.headers['accept-encoding'] ?? '';
        const text = 'zipped '.repeat(50);
        if (query === 'deflate' && accept.includes('deflate')) reply(response, 200, zlib.deflateSync(text), { 'Content-Encoding': 'deflate' });
        else if (query === 'raw' && accept.includes('deflate')) reply(response, 200, zlib.deflateRawSync(text), { 'Content-Encoding': 'deflate' });
        else if (accept.includes('gzip')) reply(response, 200, zlib.gzipSync(text), { 'Content-Encoding': 'gzip' });
        else reply(response, 200, 'plain');
      } else if (route === '/big') reply(response, 200, Buffer.alloc(9 * 1024 * 1024, 120));
      else if (route === '/redirect') reply(response, 302, '', { Location: '/hello' });
      else if (route === '/loop') reply(response, 302, '', { Location: '/loop' });
      else if (route === '/see') reply(response, 200, JSON.stringify({ authorization: request.headers.authorization ?? null, cookie: request.headers.cookie ?? null }));
      else if (route === '/away') reply(response, 302, '', { Location: `http://localhost:${server.address().port}/see` });
      else if (route === '/post-redirect') reply(response, 307, '', { Location: '/hello' });
      else if (route === '/slow') {
        response.writeHead(200, { 'Content-Length': 10 });
        response.write('01234');
        setTimeout(() => response.end('56789'), 150);
      } else if (request.method === 'POST') {
        reply(response, 201, JSON.stringify({ path: request.url, length: body.length, text: body.toString('utf8'), type: request.headers['content-type'] ?? null }), {
          'Content-Type': 'application/json',
        });
      } else reply(response, 404, 'nothing here');
    });
  });
  server.listen(0, '127.0.0.1', () => parentPort.postMessage({ port: server.address().port }));
}

/** @returns {Promise<{ url: string, close: () => void }>} */
export function startServer() {
  const worker = new Worker(new URL(import.meta.url));
  return new Promise((resolve, reject) => {
    worker.once('message', ({ port }) => resolve({ url: `http://127.0.0.1:${port}`, close: () => void worker.terminate() }));
    worker.once('error', reject);
  });
}
