// HTTP through the host: the request leaves by the route the call's scope selected (the host's network, an account's route, a session's),
// with the proxy and the client certificates the person configured, and never directly when that route does not open.
//
//   const reply = http.get('https://example.org/list.json', { headers: { accept: 'application/json' } });
//   reply.status;  reply.json();
//
// The host sends one request and answers it as received; this client owns what sits above that: redirects (a hop of `GET`, `HEAD` or
// `OPTIONS`, with `Authorization` and `Cookie` dropped when the host changes), decoding `gzip` and `deflate`, Basic credentials, and a
// body that is not in memory. Everything here is synchronous and finishes inside the slot call; `fetch` (web.js) is the same client in
// the standard's shape.
import { ConnectionError, OSError, ValueError, translate } from './errors.js';
import { decodeBody } from './inflate.js';
import { call, callOn, destroy, plain } from './reach.js';
import { tick } from './timers.js';
import { URL as SdkUrl } from './url.js';

/** The most a reply may hold that `request` returns whole, as the host's `fetch` allows it (8 MiB). */
export const MAX_REPLY_BYTES = 8 * 1024 * 1024;
const CHUNK = 64 * 1024;
const SLICE_MS = 1000;
const REDIRECTS = 20;

/** @param {string | URL} text @returns {URL} */
function parseUrl(text) {
  const Url = /** @type {typeof URL} */ (/** @type {unknown} */ (globalThis.URL ?? SdkUrl));
  try {
    return new Url(String(text));
  } catch {
    throw new ValueError('the address is not a URL');
  }
}

/** Header names and values, as the standard's `Headers` holds them (names are not case sensitive; the same name added twice is joined). */
export class Headers {
  /** @type {[string, string][]} */
  #list = [];

  /** @param {Headers | Record<string, string> | Iterable<readonly [string, string]> | null} [init] */
  constructor(init) {
    if (!init) return;
    if (init instanceof Headers) {
      this.#list = init.#list.map(([n, v]) => [n, v]);
    } else if (typeof (/** @type {any} */ (init)[Symbol.iterator]) === 'function') {
      for (const pair of /** @type {Iterable<readonly [string, string]>} */ (init)) {
        const items = [...pair];
        if (items.length !== 2) throw new TypeError('a header is a name and a value');
        this.append(items[0], items[1]);
      }
    } else {
      for (const [name, value] of Object.entries(init)) this.append(name, value);
    }
  }

  /**
   * @param {string} name
   * @param {string} value
   */
  append(name, value) {
    this.#list.push([checkName(name), checkValue(value)]);
  }

  /** @param {string} name */
  delete(name) {
    const lower = String(name).toLowerCase();
    this.#list = this.#list.filter(([n]) => n.toLowerCase() !== lower);
  }

  /** @param {string} name */
  get(name) {
    const lower = String(name).toLowerCase();
    const values = this.#list.filter(([n]) => n.toLowerCase() === lower).map(([, v]) => v);
    return values.length === 0 ? null : values.join(', ');
  }

  getSetCookie() {
    return this.#list.filter(([n]) => n.toLowerCase() === 'set-cookie').map(([, v]) => v);
  }

  /** @param {string} name */
  has(name) {
    const lower = String(name).toLowerCase();
    return this.#list.some(([n]) => n.toLowerCase() === lower);
  }

  /**
   * @param {string} name
   * @param {string} value
   */
  set(name, value) {
    const lower = String(name).toLowerCase();
    const next = /** @type {[string, string]} */ ([checkName(name), checkValue(value)]);
    const at = this.#list.findIndex(([n]) => n.toLowerCase() === lower);
    if (at < 0) {
      this.#list.push(next);
    } else {
      this.#list[at] = next;
      this.#list = this.#list.filter(([n], i) => i === at || n.toLowerCase() !== lower);
    }
  }

  /** @param {(value: string, name: string, headers: Headers) => void} callback */
  forEach(callback) {
    for (const [name, value] of this.entries()) callback(value, name, this);
  }

  /** The headers sorted by name, those of one name joined, as the standard says; names in lower case. */
  entries() {
    const names = [...new Set(this.#list.map(([n]) => n.toLowerCase()))].sort();
    return names.map((n) => /** @type {[string, string]} */ ([n, /** @type {string} */ (this.get(n))]))[Symbol.iterator]();
  }

  keys() {
    return [...this.entries()].map(([n]) => n)[Symbol.iterator]();
  }

  values() {
    return [...this.entries()].map(([, v]) => v)[Symbol.iterator]();
  }

  [Symbol.iterator]() {
    return this.entries();
  }

  /** The headers as they go on the wire: each as it was added, in order. */
  toPairs() {
    return this.#list.map(([name, value]) => ({ name, value }));
  }
}

/** @param {string} name */
function checkName(name) {
  const text = String(name);
  if (!/^[!#$%&'*+.^_`|~0-9A-Za-z-]+$/.test(text)) throw new TypeError(`'${text}' is not a header name`);
  return text;
}

/** @param {string} value */
function checkValue(value) {
  const text = String(value).trim();
  if (/[\0\r\n]/.test(text)) throw new TypeError('a header value holds a line break');
  return text;
}

/**
 * @param {Headers | Record<string, string> | Iterable<readonly [string, string]> | undefined | null} init
 */
export function headersOf(init) {
  return init instanceof Headers ? new Headers(init) : new Headers(init ?? null);
}

/** @param {string} method */
const followable = (method) => method === 'GET' || method === 'HEAD' || method === 'OPTIONS';

/** @param {Uint8Array} bytes */
function base64(bytes) {
  const alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
  let out = '';
  for (let i = 0; i < bytes.length; i += 3) {
    const n = (bytes[i] << 16) | ((bytes[i + 1] ?? 0) << 8) | (bytes[i + 2] ?? 0);
    out += alphabet[(n >> 18) & 63] + alphabet[(n >> 12) & 63];
    out += i + 1 < bytes.length ? alphabet[(n >> 6) & 63] : '=';
    out += i + 2 < bytes.length ? alphabet[n & 63] : '=';
  }
  return out;
}

/**
 * @typedef {object} RequestInit
 * @property {Headers | Record<string, string> | Iterable<readonly [string, string]>} [headers]
 * @property {string | Uint8Array | ArrayBuffer | ArrayBufferView | URLSearchParams | Iterable<Uint8Array> | null} [body] text, bytes,
 *   or an iterable of chunks (sent through a streamed request, chunked unless `bodyLength` says how long)
 * @property {unknown} [json] a value sent as JSON (`Content-Type: application/json` unless set)
 * @property {number} [bodyLength] the length of a body given as chunks
 * @property {number | [number, number]} [timeout] seconds to connect and to wait for each read, or `[connect, read]`; the host's defaults (10 and 60) without it
 * @property {number} [deadline] seconds for the whole request
 * @property {number} [redirects] hops to follow (default 20); `0` returns a redirect as it is
 * @property {boolean} [decode] decode `gzip` and `deflate` bodies and ask for them (default `true`)
 * @property {{ username: string, password: string } | [string, string]} [auth] Basic credentials
 * @property {{ aborted: boolean, reason?: unknown } | null} [signal] checked before each step
 * @property {number} [maxReplyBytes] the most a reply returned whole may hold (default 8 MiB)
 * @property {boolean} [stream] answer a `StreamedReply`, read as it comes
 */

/**
 * @typedef {object} Prepared
 * @property {string} method
 * @property {string} url
 * @property {Headers} headers
 * @property {Uint8Array | Iterable<Uint8Array> | null} body
 * @property {number | null} bodyLength
 * @property {number | null} connectMs
 * @property {number | null} readMs
 * @property {number | null} deadlineMs
 * @property {boolean} decode
 * @property {number} redirects
 * @property {{ aborted: boolean, reason?: unknown } | null} signal
 * @property {number} maxReply
 */

/**
 * @param {string} method
 * @param {string | URL} address
 * @param {RequestInit} init
 * @returns {Prepared}
 */
export function prepare(method, address, init) {
  if (typeof method !== 'string' || !/^[A-Za-z]+$/.test(method)) throw new ValueError('the method is a word');
  const url = parseUrl(address);
  if (url.protocol !== 'http:' && url.protocol !== 'https:') throw new ValueError(`unsupported URL scheme '${url.protocol.replace(/:$/, '')}'`);
  const headers = headersOf(init.headers);
  const decode = init.decode ?? true;
  if (url.username || url.password) throw new ValueError('a URL carries no credentials: pass them as `auth`');
  const credentials = init.auth ? (Array.isArray(init.auth) ? init.auth : [init.auth.username, init.auth.password]) : null;
  url.hash = '';
  if (credentials && !headers.has('authorization')) {
    headers.set('Authorization', `Basic ${base64(new TextEncoder().encode(`${credentials[0]}:${credentials[1]}`))}`);
  }
  if (decode && !headers.has('accept-encoding')) headers.set('Accept-Encoding', 'gzip, deflate');
  let body = init.body ?? null;
  if (init.json !== undefined) {
    body = JSON.stringify(init.json);
    if (!headers.has('content-type')) headers.set('Content-Type', 'application/json');
  }
  /** @type {Uint8Array | Iterable<Uint8Array> | null} */
  let bytes = null;
  if (typeof body === 'string') {
    bytes = new TextEncoder().encode(body);
  } else if (typeof URLSearchParams !== 'undefined' && body instanceof URLSearchParams) {
    bytes = new TextEncoder().encode(body.toString());
    if (!headers.has('content-type')) headers.set('Content-Type', 'application/x-www-form-urlencoded;charset=UTF-8');
  } else if (body instanceof Uint8Array) {
    bytes = body;
  } else if (body instanceof ArrayBuffer) {
    bytes = new Uint8Array(body);
  } else if (ArrayBuffer.isView(body)) {
    bytes = new Uint8Array(body.buffer, body.byteOffset, body.byteLength);
  } else if (body !== null) {
    bytes = /** @type {Iterable<Uint8Array>} */ (body);
  }
  const timeout = init.timeout;
  const pair = timeout === undefined ? null : Array.isArray(timeout) ? timeout : [timeout, timeout];
  const ms = (/** @type {number | null | undefined} */ seconds) => (seconds === undefined || seconds === null ? null : Math.max(1, Math.round(seconds * 1000)));
  return {
    method: method.toUpperCase(),
    url: url.href,
    headers,
    body: bytes,
    bodyLength: init.bodyLength ?? (bytes instanceof Uint8Array ? bytes.length : null),
    connectMs: pair ? ms(pair[0]) : null,
    readMs: pair ? ms(pair[1]) : null,
    deadlineMs: ms(init.deadline),
    decode,
    redirects: init.redirects ?? REDIRECTS,
    signal: init.signal ?? null,
    maxReply: init.maxReplyBytes ?? MAX_REPLY_BYTES,
  };
}

/** @param {{ aborted: boolean, reason?: unknown } | null} signal */
export function checkAborted(signal) {
  if (signal && signal.aborted) {
    if (signal.reason instanceof Error) throw signal.reason;
    const error = new Error('the request was aborted');
    error.name = 'AbortError';
    throw error;
  }
}

/** @param {Prepared} p */
function wireRequest(p) {
  /** @type {Record<string, unknown>} */
  const request = { method: p.method, url: p.url, headers: p.headers.toPairs(), max_redirects: 0, decode: false };
  if (p.connectMs !== null) request.connect_timeout_ms = p.connectMs;
  if (p.readMs !== null) request.read_timeout_ms = p.readMs;
  if (p.deadlineMs !== null) request.deadline_ms = p.deadlineMs;
  if (p.bodyLength !== null) request.body_length = p.bodyLength;
  return request;
}

/** @param {any} head the host's reply head */
function statusOf(head) {
  return { status: Number(head.status), reason: String(head.reason ?? ''), url: String(head.url) };
}

/** @param {any} head */
function headersOfHead(head) {
  const headers = new Headers();
  for (const item of head.headers ?? []) headers.append(item.name, item.value);
  return headers;
}

/** The body of a reply the host is still sending: `read` and `close`. */
class Body {
  #exchange;
  #ended = false;
  #signal;

  /**
   * @param {any} exchange
   * @param {{ aborted: boolean, reason?: unknown } | null} signal
   */
  constructor(exchange, signal) {
    this.#exchange = exchange;
    this.#signal = signal;
  }

  /**
   * @param {number} max
   * @returns {Uint8Array | null} some bytes, or `null` at the end
   */
  some(max) {
    if (this.#ended || this.#exchange === null) return null;
    for (;;) {
      checkAborted(this.#signal);
      const buffer = new Uint8Array(Math.min(max, CHUNK));
      let count;
      try {
        count = Number(this.#exchange.read(buffer, BigInt(SLICE_MS)));
      } catch (error) {
        throw translate(error);
      }
      if (count < 0) {
        this.#ended = true;
        this.close();
        return null;
      }
      if (count > 0) return buffer.slice(0, count);
      tick();
    }
  }

  all() {
    /** @type {Uint8Array[]} */
    const pieces = [];
    let total = 0;
    for (;;) {
      const piece = this.some(CHUNK);
      if (piece === null) break;
      pieces.push(piece);
      total += piece.length;
    }
    const out = new Uint8Array(total);
    let at = 0;
    for (const piece of pieces) {
      out.set(piece, at);
      at += piece.length;
    }
    return out;
  }

  close() {
    const exchange = this.#exchange;
    this.#exchange = null;
    if (exchange === null) return;
    if (!this.#ended) {
      try {
        exchange.cancel();
      } catch {
        // Already ended: nothing to cancel.
      }
    }
    destroy(exchange);
  }
}

/** @param {Headers} headers @param {Uint8Array} body */
function textOf(headers, body) {
  const charset = /charset\s*=\s*"?([^\s;"]+)/i.exec(headers.get('content-type') ?? '')?.[1];
  try {
    return new TextDecoder(charset ?? 'utf-8').decode(body);
  } catch {
    return new TextDecoder().decode(body);
  }
}

/** A reply read whole: its head and its `body` bytes. */
export class HttpReply {
  /**
   * @param {{ status: number, statusText: string, headers: Headers, url: string, body: Uint8Array, redirected?: boolean }} parts
   */
  constructor(parts) {
    this.status = parts.status;
    this.statusText = parts.statusText;
    this.headers = parts.headers;
    /** The address the reply came from, after redirects. */
    this.url = parts.url;
    this.body = parts.body;
    this.redirected = parts.redirected ?? false;
  }

  /** Whether the status is 200 to 299. */
  get ok() {
    return this.status >= 200 && this.status < 300;
  }

  bytes() {
    return this.body;
  }

  /** The body as text, in the charset the `Content-Type` names (UTF-8 without one). */
  text() {
    return textOf(this.headers, this.body);
  }

  json() {
    return JSON.parse(this.text());
  }
}

/** A reply whose body is still being sent by the host: read it as it comes, and close it (or read it to its end) within the slot call. */
export class StreamedReply {
  #body;
  #coding;
  /** @type {Uint8Array | null} */
  #decoded = null;
  #at = 0;

  /**
   * @param {{ status: number, statusText: string, headers: Headers, url: string, redirected?: boolean }} head
   * @param {Body} body
   * @param {string} coding the `Content-Encoding` to undo; `''` for none
   */
  constructor(head, body, coding) {
    this.status = head.status;
    this.statusText = head.statusText;
    this.headers = head.headers;
    this.url = head.url;
    this.redirected = head.redirected ?? false;
    this.#body = body;
    this.#coding = coding;
  }

  get ok() {
    return this.status >= 200 && this.status < 300;
  }

  /**
   * The next bytes of the body (up to `size`, and at least one unless it has ended: then none); all of it without a size. A body in a
   * coding the client decodes is read whole first, and handed out from there.
   * @param {number} [size]
   * @returns {Uint8Array}
   */
  read(size) {
    const all = size === undefined || size < 0;
    if (this.#coding && this.#decoded === null) {
      const raw = this.#body.all();
      this.#decoded = raw.length === 0 ? raw : (decodeBody(this.#coding, raw) ?? raw);
    }
    if (this.#decoded !== null) {
      const end = all ? this.#decoded.length : Math.min(this.#decoded.length, this.#at + size);
      const piece = this.#decoded.slice(this.#at, end);
      this.#at = end;
      return piece;
    }
    return all ? this.#body.all() : (this.#body.some(size) ?? new Uint8Array(0));
  }

  bytes() {
    return this.read();
  }

  text() {
    return textOf(this.headers, this.read());
  }

  json() {
    return JSON.parse(this.text());
  }

  /** The chunks of the body, as they come. */
  *[Symbol.iterator]() {
    for (;;) {
      const piece = this.read(CHUNK);
      if (piece.length === 0) return;
      yield piece;
    }
  }

  close() {
    this.#body.close();
  }

  cancel() {
    this.close();
  }

  [Symbol.dispose ?? Symbol.for('Symbol.dispose')]() {
    this.close();
  }
}

/**
 * @param {any} exchange
 * @param {Iterable<Uint8Array>} chunks
 * @param {{ aborted: boolean, reason?: unknown } | null} signal
 */
function pump(exchange, chunks, signal) {
  for (const chunk of chunks) {
    let piece = chunk instanceof Uint8Array ? chunk : new Uint8Array(chunk);
    while (piece.length > 0) {
      checkAborted(signal);
      const taken = Number(exchange.write(piece));
      if (taken <= 0) throw new OSError('the host took no more of the request body', 'EIO', 5);
      piece = piece.slice(taken);
    }
  }
}

/**
 * Sends one hop. The reply is whole (through the host's `fetch`) unless the body is not in memory or `stream` asks for it as it comes.
 * @param {Prepared} p
 * @param {boolean} stream
 * @param {any} [via] the egress to send by; the call's own route when none
 * @returns {{ head: any, body: Uint8Array | null, exchange: any }}
 */
function send(p, stream, via) {
  checkAborted(p.signal);
  /** @type {(name: string, request: unknown) => any} */
  const go = via ? (name, wire) => callOn(via, name, wire) : (name, wire) => call(name, wire);
  const request = wireRequest(p);
  const inMemory = p.body === null || p.body instanceof Uint8Array;
  if (!stream && inMemory) {
    if (p.body !== null) request.body = p.body;
    request.max_reply_bytes = p.maxReply;
    const reply = go('fetch', request);
    return { head: reply.head, body: reply.body instanceof Uint8Array ? reply.body : new Uint8Array(reply.body ?? []), exchange: null };
  }
  const exchange = go('begin', request);
  try {
    if (p.body !== null) pump(exchange, p.body instanceof Uint8Array ? [p.body] : p.body, p.signal);
    return { head: plain(exchange.finish()), body: null, exchange };
  } catch (error) {
    try {
      exchange.cancel();
    } catch {
      // The exchange is being given up.
    }
    destroy(exchange);
    throw translate(error);
  }
}

/** @param {number} status */
const redirects = (status) => status === 301 || status === 302 || status === 303 || status === 307 || status === 308;

/**
 * Where a redirect goes, and what the next hop is: its headers lose the credentials when the origin changes.
 * @param {Prepared} p
 * @param {{ status: number }} head
 * @param {string} location
 * @returns {Prepared}
 */
function nextHop(p, head, location) {
  const from = parseUrl(p.url);
  const to = (() => {
    try {
      return new (/** @type {typeof URL} */ (/** @type {unknown} */ (globalThis.URL ?? SdkUrl)))(location, from.href);
    } catch {
      throw new ConnectionError('the reply redirects to an address that is not a URL');
    }
  })();
  if (to.protocol !== 'http:' && to.protocol !== 'https:') throw new ConnectionError(`the reply redirects to '${to.protocol.replace(/:$/, '')}', which is not HTTP`);
  to.hash = '';
  const headers = new Headers(p.headers);
  if (to.origin !== from.origin) for (const name of ['authorization', 'cookie', 'proxy-authorization']) headers.delete(name);
  return { ...p, url: to.href, method: head.status === 303 && p.method !== 'HEAD' ? 'GET' : p.method, headers, body: null, bodyLength: null };
}

/**
 * One request. The reply is read whole (`HttpReply`), or as it comes (`StreamedReply`) with `stream: true`. Redirects of a `GET`,
 * `HEAD` or `OPTIONS` are followed (`redirects` hops, 20 by default); any other method's redirect is the reply. An error status is a
 * reply, not an error; a request that cannot be made raises `TimeoutError`, `ConnectionError` (a refused connection, a route that does
 * not open), `TlsError`, or `OSError` for a reply too long to hold whole (`EFBIG`).
 * @param {string} method
 * @param {string | URL} url
 * @param {RequestInit} [init]
 * @param {any} [via] the egress to send by (`host().egress()` makes one of these); the call's own route when none
 * @returns {HttpReply | StreamedReply}
 */
export function request(method, url, init = {}, via) {
  let p = prepare(method, url, init);
  const first = p.url;
  let hops = 0;
  for (;;) {
    const sent = send(p, init.stream === true, via);
    const head = statusOf(sent.head);
    const headers = headersOfHead(sent.head);
    const location = headers.get('location');
    if (redirects(head.status) && location !== null && followable(p.method) && p.redirects > 0) {
      if (sent.exchange) {
        try {
          sent.exchange.cancel();
        } catch {
          // The hop is being given up.
        }
        destroy(sent.exchange);
      }
      hops += 1;
      if (hops > p.redirects) throw new ConnectionError('too many redirects');
      p = nextHop(p, head, location);
      continue;
    }
    const coding = p.decode && p.method !== 'HEAD' && head.status !== 204 && head.status !== 304 ? (headers.get('content-encoding') ?? '').trim().toLowerCase() : '';
    const parts = { status: head.status, statusText: head.reason, headers, url: head.url, redirected: hops > 0 || head.url !== first };
    if (sent.exchange) {
      const streamed = new StreamedReply(parts, new Body(sent.exchange, p.signal), coding === 'identity' ? '' : coding);
      if (init.stream === true) return streamed;
      // A body that was not in memory still answers whole when the caller did not ask for a stream.
      try {
        return new HttpReply({ ...parts, body: streamed.read() });
      } finally {
        streamed.close();
      }
    }
    const raw = /** @type {Uint8Array} */ (sent.body);
    const body = coding && coding !== 'identity' && raw.length > 0 ? (decodeBody(coding, raw) ?? raw) : raw;
    return new HttpReply({ ...parts, body });
  }
}

/**
 * A request whose body the caller writes as it goes, and whose reply is read as it comes: `write` (any number of times), then `finish`.
 * No redirect is followed, since the body may not be sent twice.
 */
export class Exchange {
  #exchange;
  #prepared;
  #finished = false;

  /**
   * @param {any} exchange
   * @param {Prepared} prepared
   * @internal
   */
  constructor(exchange, prepared) {
    this.#exchange = exchange;
    this.#prepared = prepared;
  }

  /** @param {Uint8Array | string} data */
  write(data) {
    if (this.#finished) throw new ValueError('the request body is finished');
    pump(this.#exchange, [typeof data === 'string' ? new TextEncoder().encode(data) : data], this.#prepared.signal);
  }

  /**
   * Ends the body and waits for the reply's head.
   * @returns {StreamedReply}
   */
  finish() {
    if (this.#finished) throw new ValueError('the request is finished');
    this.#finished = true;
    let head;
    try {
      head = plain(this.#exchange.finish());
    } catch (error) {
      this.cancel();
      throw translate(error);
    }
    const headers = headersOfHead(head);
    const status = statusOf(head);
    const coding = this.#prepared.decode ? (headers.get('content-encoding') ?? '').trim().toLowerCase() : '';
    return new StreamedReply({ status: status.status, statusText: status.reason, headers, url: status.url }, new Body(this.#exchange, this.#prepared.signal), coding === 'identity' ? '' : coding);
  }

  /** Ends the request and drops the connection. */
  cancel() {
    const exchange = this.#exchange;
    this.#exchange = null;
    if (exchange === null) return;
    try {
      exchange.cancel();
    } catch {
      // Already ended.
    }
    destroy(exchange);
  }
}

/**
 * Opens a request whose body is written by `exchange.write`.
 * @param {string} method
 * @param {string | URL} url
 * @param {RequestInit} [init] `body` is ignored; `bodyLength` says how long the written body will be (chunked without it)
 * @param {any} [via] the egress to send by; the call's own route when none
 */
export function open(method, url, init = {}, via) {
  const p = prepare(method, url, { ...init, body: null });
  checkAborted(p.signal);
  p.bodyLength = init.bodyLength ?? null;
  return new Exchange(via ? callOn(via, 'begin', wireRequest(p)) : call('begin', wireRequest(p)), p);
}

/**
 * @param {string | URL} url
 * @param {RequestInit} [init]
 */
function get(url, init) {
  return request('GET', url, init);
}

/**
 * @param {string | URL} url
 * @param {RequestInit['body']} body
 * @param {RequestInit} [init]
 */
function post(url, body, init) {
  return request('POST', url, { ...init, body });
}

/** The client: `http.request(method, url, init)`, `http.get`, `http.post` and `http.open`. */
export const http = {
  request: /** @type {{ (method: string, url: string | URL, init?: RequestInit & { stream: true }): StreamedReply, (method: string, url: string | URL, init?: RequestInit): HttpReply }} */ (
    /** @type {unknown} */ (request)
  ),
  get: /** @type {{ (url: string | URL, init: RequestInit & { stream: true }): StreamedReply, (url: string | URL, init?: RequestInit): HttpReply }} */ (
    /** @type {unknown} */ (get)
  ),
  post: /** @type {{ (url: string | URL, body: RequestInit['body'], init: RequestInit & { stream: true }): StreamedReply, (url: string | URL, body: RequestInit['body'], init?: RequestInit): HttpReply }} */ (
    /** @type {unknown} */ (post)
  ),
  open,
};
