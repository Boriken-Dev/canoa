// The standard's `fetch`, `Request`, `Response` and `AbortController` over the host's HTTP (http.js), for ported code and top-level
// `await`. A promise it answers is already settled, since a slot's answer cannot wait for one; inside a slot prefer `http`, which
// answers the reply itself.
//
// `install()` puts what the engine lacks on `globalThis` (`URL`, `URLSearchParams`, `Headers`, `Request`, `Response`, `fetch`,
// `AbortController`, `AbortSignal`, `setTimeout`, `setInterval` and their clears) and leaves what it has alone: Node keeps its own, and
// this module's `fetch` is still the one that goes through the host.
import { Headers, HttpReply, checkAborted, headersOf, request } from './http.js';
import { clearInterval, clearTimeout, setInterval, setTimeout } from './timers.js';
import { URL, URLSearchParams } from './url.js';

/** What an aborted request raises. */
export class AbortError extends Error {
  /** @param {string} [message] */
  constructor(message = 'This operation was aborted') {
    super(message);
    this.name = 'AbortError';
  }
}

/** The signal of an `AbortController`. */
export class AbortSignal {
  aborted = false;
  /** @type {unknown} */
  reason = undefined;
  /** @type {((event: { type: string }) => void) | null} */
  onabort = null;
  /** @type {Set<(event: { type: string }) => void>} */
  #listeners = new Set();

  /** @internal @param {unknown} [reason] */
  abort(reason) {
    if (this.aborted) return;
    this.aborted = true;
    this.reason = reason ?? new AbortError();
    const event = { type: 'abort' };
    this.onabort?.(event);
    for (const listener of [...this.#listeners]) listener(event);
  }

  /**
   * @param {string} type
   * @param {(event: { type: string }) => void} listener
   */
  addEventListener(type, listener) {
    if (type === 'abort') this.#listeners.add(listener);
  }

  /**
   * @param {string} type
   * @param {(event: { type: string }) => void} listener
   */
  removeEventListener(type, listener) {
    if (type === 'abort') this.#listeners.delete(listener);
  }

  throwIfAborted() {
    if (this.aborted) throw this.reason;
  }

  /** @param {unknown} [reason] */
  static abort(reason) {
    const signal = new AbortSignal();
    signal.abort(reason);
    return signal;
  }
}

/** A way to abort a request: pass `signal` as `init.signal`, call `abort()`. */
export class AbortController {
  signal = new AbortSignal();

  /** @param {unknown} [reason] */
  abort(reason) {
    this.signal.abort(reason);
  }
}

/** @param {unknown} body */
function bodyBytes(body) {
  if (body === null || body === undefined) return null;
  if (typeof body === 'string') return new TextEncoder().encode(body);
  if (body instanceof Uint8Array) return body;
  if (body instanceof ArrayBuffer) return new Uint8Array(body);
  if (ArrayBuffer.isView(body)) return new Uint8Array(body.buffer, body.byteOffset, body.byteLength);
  if (body instanceof URLSearchParams || (typeof URLSearchParams !== 'undefined' && body instanceof globalThis.URLSearchParams)) {
    return new TextEncoder().encode(String(body));
  }
  throw new TypeError('the body is text, bytes or search parameters; stream a body through http.open');
}

/** A body a `Request` or `Response` holds, read once. */
class Body {
  #bytes;
  used = false;

  /** @param {Uint8Array | null} bytes */
  constructor(bytes) {
    this.#bytes = bytes ?? new Uint8Array(0);
  }

  get present() {
    return this.#bytes.length > 0;
  }

  take() {
    if (this.used) return Promise.reject(new TypeError('the body has already been read'));
    this.used = true;
    return Promise.resolve(this.#bytes);
  }

  peek() {
    return this.#bytes;
  }
}

/** @param {Headers} headers @param {string | null} type */
function defaultType(headers, type) {
  if (type && !headers.has('content-type')) headers.set('Content-Type', type);
}

/** @param {unknown} body */
function typeOfBody(body) {
  if (typeof body === 'string') return 'text/plain;charset=UTF-8';
  if (typeof URLSearchParams !== 'undefined' && body instanceof URLSearchParams) return 'application/x-www-form-urlencoded;charset=UTF-8';
  return null;
}

/** What `fetch` sends: an address, a method, headers and a body in memory. */
export class Request {
  #body;
  /** @type {string} */
  url;
  /** @type {string} */
  method;
  /** @type {Headers} */
  headers;
  /** @type {{ aborted: boolean, reason?: unknown }} */
  signal;
  /** @type {'follow' | 'manual' | 'error'} */
  redirect;

  /**
   * @param {string | URL | Request} input
   * @param {RequestInit} [init]
   */
  constructor(input, init = {}) {
    /** @type {Request | null} */
    const from = input instanceof Request ? input : null;
    this.url = from ? from.url : String(input);
    this.method = String(init.method ?? from?.method ?? 'GET').toUpperCase();
    this.headers = headersOf(init.headers ?? from?.headers);
    this.signal = init.signal ?? from?.signal ?? new AbortSignal();
    this.redirect = init.redirect ?? from?.redirect ?? 'follow';
    if ((this.method === 'GET' || this.method === 'HEAD') && init.body !== undefined && init.body !== null) {
      throw new TypeError(`a ${this.method} request has no body`);
    }
    this.#body = new Body(bodyBytes(init.body !== undefined ? init.body : from ? from.#body.peek() : null));
    if (init.body !== undefined) defaultType(this.headers, typeOfBody(init.body));
  }

  get bodyUsed() {
    return this.#body.used;
  }

  /** @returns {Uint8Array | null} the body, for the client */
  bodyForSend() {
    return this.#body.present ? this.#body.peek() : null;
  }

  async arrayBuffer() {
    const bytes = await this.#body.take();
    return bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);
  }

  async bytes() {
    return (await this.#body.take()).slice();
  }

  async text() {
    return new TextDecoder().decode(await this.#body.take());
  }

  async json() {
    return JSON.parse(await this.text());
  }

  clone() {
    return new Request(this);
  }
}

/** What `fetch` answers. Its body methods answer promises that are already settled. */
export class Response {
  #body;

  /**
   * @param {BodyInit | null} [body]
   * @param {{ status?: number, statusText?: string, headers?: HeadersInit, url?: string, redirected?: boolean }} [init]
   */
  constructor(body = null, init = {}) {
    this.status = init.status ?? 200;
    if (!Number.isInteger(this.status) || this.status < 200 || this.status > 599) throw new RangeError('a status is a number from 200 to 599');
    this.statusText = init.statusText ?? '';
    this.headers = headersOf(/** @type {any} */ (init.headers));
    this.url = init.url ?? '';
    this.redirected = init.redirected ?? false;
    this.type = 'basic';
    this.#body = new Body(bodyBytes(body));
    defaultType(this.headers, typeOfBody(body));
  }

  get ok() {
    return this.status >= 200 && this.status < 300;
  }

  get bodyUsed() {
    return this.#body.used;
  }

  async arrayBuffer() {
    const bytes = await this.#body.take();
    return bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);
  }

  async bytes() {
    return (await this.#body.take()).slice();
  }

  async text() {
    const bytes = await this.#body.take();
    const charset = /charset\s*=\s*"?([^\s;"]+)/i.exec(this.headers.get('content-type') ?? '')?.[1];
    try {
      return new TextDecoder(charset ?? 'utf-8').decode(bytes);
    } catch {
      return new TextDecoder().decode(bytes);
    }
  }

  async json() {
    return JSON.parse(await this.text());
  }

  clone() {
    if (this.#body.used) throw new TypeError('the body has already been read');
    return new Response(this.#body.peek().slice(), { status: this.status, statusText: this.statusText, headers: this.headers, url: this.url, redirected: this.redirected });
  }

  /** @param {unknown} data @param {{ status?: number, headers?: HeadersInit }} [init] */
  static json(data, init = {}) {
    const headers = headersOf(/** @type {any} */ (init.headers));
    defaultType(headers, 'application/json');
    return new Response(JSON.stringify(data), { ...init, headers });
  }
}

/**
 * The reply of `fetch` as a `Response`.
 * @param {HttpReply} reply
 */
function responseOf(reply) {
  return new Response(reply.body, { status: reply.status, statusText: reply.statusText, headers: reply.headers, url: reply.url, redirected: reply.redirected });
}

/**
 * The standard's `fetch`, through the host. The promise is already settled. A failure to make the request rejects with a `TypeError`
 * (`fetch failed`) whose `cause` is the SDK's error (`TimeoutError`, `ConnectionError`, ...); an abort rejects with the `AbortError`.
 * @param {string | URL | Request} input
 * @param {RequestInit} [init]
 * @returns {Promise<Response>}
 */
export function fetch(input, init = {}) {
  return fetchBy(undefined, input, init);
}

/**
 * `fetch` by the egress `via` (an object `host().egress()` made), or by the call's own route when none.
 * @param {any} via
 * @param {string | URL | Request} input
 * @param {RequestInit} [init]
 * @returns {Promise<Response>}
 */
export function fetchBy(via, input, init = {}) {
  try {
    const req = new Request(input, init);
    checkAborted(req.signal);
    const redirect = req.redirect;
    const reply = /** @type {HttpReply} */ (
      request(req.method, req.url, {
        headers: req.headers,
        body: req.bodyForSend(),
        signal: req.signal,
        redirects: redirect === 'follow' ? undefined : 0,
      }, via)
    );
    if (redirect === 'error' && reply.status >= 300 && reply.status < 400 && reply.headers.has('location')) {
      throw new TypeError('the request was redirected, which it refuses');
    }
    return Promise.resolve(responseOf(reply));
  } catch (error) {
    if (error instanceof Error && (error.name === 'AbortError' || error instanceof TypeError)) return Promise.reject(error);
    return Promise.reject(new TypeError('fetch failed', { cause: error }));
  }
}

/**
 * @typedef {Headers | Record<string, string> | Iterable<readonly [string, string]>} HeadersInit
 * @typedef {string | Uint8Array | ArrayBuffer | ArrayBufferView | URLSearchParams} BodyInit
 * @typedef {object} RequestInit
 * @property {string} [method]
 * @property {HeadersInit} [headers]
 * @property {BodyInit | null} [body]
 * @property {{ aborted: boolean, reason?: unknown } | null} [signal]
 * @property {'follow' | 'manual' | 'error'} [redirect]
 */

const globals = {
  URL,
  URLSearchParams,
  Headers,
  Request,
  Response,
  fetch,
  AbortController,
  AbortSignal,
  setTimeout,
  setInterval,
  clearTimeout,
  clearInterval,
};

/**
 * Puts on `globalThis` what the engine has not got. Returns the names it added.
 * @returns {string[]}
 */
export function install() {
  /** @type {string[]} */
  const added = [];
  const target = /** @type {Record<string, unknown>} */ (/** @type {unknown} */ (globalThis));
  for (const [name, value] of Object.entries(globals)) {
    if (target[name] === undefined) {
      target[name] = value;
      added.push(name);
    }
  }
  return added;
}

install();
