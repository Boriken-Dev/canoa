// The `sdk_provider` kind: a vendor's client for an account type, opened over the HTTP the host lends. `describe` answers what the
// client is and implements, with nothing run and no connection opened. `open` returns an `Sdk` over `http`, which the provider owns
// from then on and destroys.
import { Unsupported } from 'guatiao';
import { destroy, plain } from './reach.js';
import { Provider } from './slots.js';

import * as kinds from './kinds.js';

/** An opened client, answered by `SdkProvider.open`. Override the operations `describe` declared; the others refuse with `Unsupported`. */
export class Sdk {
  models() {
    throw new Unsupported('this client lists no models');
  }

  /** @param {unknown} _request */
  chat(_request) {
    throw new Unsupported('this client does not chat');
  }

  /** @param {unknown} _request */
  embed(_request) {
    throw new Unsupported('this client does not embed');
  }

  /** @param {unknown} _request */
  rerank(_request) {
    throw new Unsupported('this client does not rerank');
  }

  /** @param {unknown} _request a `transcribe_request`: the audio's bytes in `audio.data` */
  transcribe(_request) {
    throw new Unsupported('this client does not transcribe');
  }

  /** @param {unknown} _request a `speak_request` */
  speak(_request) {
    throw new Unsupported('this client does not speak');
  }

  /** @param {unknown} _request a `speak_request`; answers an `AudioStream` whose `next()` is a `speak_chunk` (no `audio` is the end) */
  speakStream(_request) {
    throw new Unsupported('this client does not speak as it goes');
  }
}

/** Subclass it and implement `describe` and `open`. */
export class SdkProvider extends Provider {
  static kinds = [kinds.SdkProvider];

  describe() {
    throw new Unsupported('describe is not implemented');
  }

  /**
   * @param {unknown} _request
   * @param {unknown} _http the host's `lent_http`, destroyed by the provider
   * @returns {object} an `Sdk`
   */
  open(_request, _http) {
    throw new Unsupported('open is not implemented');
  }
}

/** A `multipart/form-data` body: `text` and `file` add parts, `contentType` is the header's value (it names the boundary), `finish()` the bytes. */
export class Multipart {
  /** @type {Uint8Array[]} */
  #parts = [];
  #encoder = new TextEncoder();

  /** @param {string} [boundary] */
  constructor(boundary) {
    this.boundary = boundary ?? `canoa-${Math.random().toString(16).slice(2)}${Date.now().toString(16)}`;
  }

  /** @param {string} text */
  static #quoted(text) {
    return text.replace(/\\/g, '\\\\').replace(/"/g, '\\"').replace(/[\r\n]/g, ' ');
  }

  /**
   * @param {string} name
   * @param {string} value
   */
  text(name, value) {
    this.#parts.push(this.#encoder.encode(`--${this.boundary}\r\nContent-Disposition: form-data; name="${Multipart.#quoted(name)}"\r\n\r\n${value}\r\n`));
    return this;
  }

  /**
   * @param {string} name
   * @param {string} fileName
   * @param {string} contentType
   * @param {Uint8Array} data
   */
  file(name, fileName, contentType, data) {
    const head = `--${this.boundary}\r\nContent-Disposition: form-data; name="${Multipart.#quoted(name)}"; filename="${Multipart.#quoted(fileName)}"\r\nContent-Type: ${contentType}\r\n\r\n`;
    this.#parts.push(this.#encoder.encode(head), data, this.#encoder.encode('\r\n'));
    return this;
  }

  get contentType() {
    return `multipart/form-data; boundary=${this.boundary}`;
  }

  finish() {
    const pieces = [...this.#parts, this.#encoder.encode(`--${this.boundary}--\r\n`)];
    const out = new Uint8Array(pieces.reduce((n, p) => n + p.length, 0));
    let at = 0;
    for (const piece of pieces) {
      out.set(piece, at);
      at += piece.length;
    }
    return out;
  }
}

/** What the host's HTTP answered: `status`, `body` (a `Uint8Array`, as the service sent it) and `contentType` (or `null`). A status is an answer. */
export class LentReply {
  /**
   * @param {number} status
   * @param {Uint8Array} body
   * @param {string | null} contentType
   */
  constructor(status, body, contentType) {
    this.status = status;
    this.body = body;
    this.contentType = contentType;
  }

  get ok() {
    return this.status >= 200 && this.status < 300;
  }

  /** The body as text, in the charset the content type names (UTF-8 without one). */
  text() {
    const charset = /charset\s*=\s*"?([^\s;"]+)/i.exec(this.contentType ?? '')?.[1] ?? 'utf-8';
    try {
      return new TextDecoder(charset).decode(this.body);
    } catch {
      return new TextDecoder().decode(this.body);
    }
  }

  json() {
    return JSON.parse(this.text());
  }

  raiseForStatus() {
    if (!this.ok) throw new Error(`the service answered ${this.status}`);
    return this;
  }
}

/**
 * An answer whose body is still arriving: `status`, `contentType` and `headers` (a list of `[name, value]`) are there at once, and
 * iterating gives the body's bytes a chunk at a time, as the host receives them (`for (const chunk of answer)`, or
 * `for await (const chunk of answer)`). A status is an answer, not an error; a body that cannot be finished (the time ran out, the
 * answer was longer than `maxBytes`) throws from the iteration, after the chunks that came. Reading to the end or `close()` ends it.
 */
export class LentStream {
  #body;

  /** @param {any} body the host's `LentBody` */
  constructor(body) {
    this.#body = body;
    try {
      const head = plain(body.head());
      this.status = Number(head.status);
      /** @type {string | null} */
      this.contentType = head.content_type ?? null;
      /** @type {[string, string][]} */
      this.headers = (head.headers ?? []).map((/** @type {{ name: string, value: string }} */ item) => [item.name, item.value]);
    } catch (error) {
      this.close();
      throw error;
    }
  }

  get ok() {
    return this.status >= 200 && this.status < 300;
  }

  /** @returns {Uint8Array | null} the next chunk, or `null` at the end */
  next() {
    const body = this.#body;
    if (body === null) return null;
    let chunk;
    try {
      chunk = plain(body.next());
    } catch (error) {
      this.close();
      throw error;
    }
    if (chunk.data === undefined || chunk.data === null) {
      this.close();
      return null;
    }
    return chunk.data instanceof Uint8Array ? chunk.data : new Uint8Array(chunk.data);
  }

  /** What is left of the body, read to its end. */
  read() {
    /** @type {Uint8Array[]} */
    const pieces = [];
    for (const piece of this) pieces.push(piece);
    const out = new Uint8Array(pieces.reduce((n, p) => n + p.length, 0));
    let at = 0;
    for (const piece of pieces) {
      out.set(piece, at);
      at += piece.length;
    }
    return out;
  }

  *[Symbol.iterator]() {
    try {
      for (let piece = this.next(); piece !== null; piece = this.next()) yield piece;
    } finally {
      this.close();
    }
  }

  async *[Symbol.asyncIterator]() {
    try {
      for (let piece = this.next(); piece !== null; piece = this.next()) yield piece;
    } finally {
      this.close();
    }
  }

  /** Ends the body early and drops the connection; reading to the end does it too. */
  close() {
    const body = this.#body;
    this.#body = null;
    if (body === null) return;
    try {
      body.stop();
    } catch {
      // The body is being given up.
    }
    destroy(body);
  }

  [Symbol.dispose ?? Symbol.for('Symbol.dispose')]() {
    this.close();
  }
}

/**
 * @typedef {object} LentOptions
 * @property {Record<string, string>} [headers]
 * @property {number} [maxBytes]
 * @property {number} [timeoutSecs]
 */

/**
 * The HTTP the host lends an `sdk_provider` (a `LentHttp`), with the verbs a client writes. Paths are below the account's address
 * (`/models`, never a URL); the host applies the credential, the person's network and the answer limit.
 */
export class LentClient {
  /** @param {any} http the `LentHttp` `open` was given */
  constructor(http) {
    this.http = http;
  }

  /**
   * @param {string} method
   * @param {string} path
   * @param {LentOptions & { body?: Uint8Array | string | null }} [options]
   */
  request(method, path, options = {}) {
    const reply = plain(this.http.request(LentClient.#wire(method, path, options)));
    const body = reply.body instanceof Uint8Array ? reply.body : new Uint8Array(reply.body ?? []);
    return new LentReply(Number(reply.status), body, reply.content_type ?? null);
  }

  /**
   * The same request, answered as soon as its head has come: the body is read from the `LentStream` as it arrives. `maxBytes` counts
   * across the chunks and `timeoutSecs` runs to the last byte.
   * @param {string} method
   * @param {string} path
   * @param {LentOptions & { body?: Uint8Array | string | null }} [options]
   */
  stream(method, path, options = {}) {
    return new LentStream(this.http.stream(LentClient.#wire(method, path, options)));
  }

  /**
   * POSTs `value` as JSON and answers the body as it arrives.
   * @param {string} path
   * @param {unknown} value
   * @param {LentOptions} [options]
   */
  streamJson(path, value, options = {}) {
    return this.stream('POST', path, { ...options, headers: { 'content-type': 'application/json', ...options.headers }, body: JSON.stringify(value) });
  }

  /**
   * @param {string} method
   * @param {string} path
   * @param {LentOptions & { body?: Uint8Array | string | null }} options
   */
  static #wire(method, path, options) {
    /** @type {Record<string, unknown>} */
    const wire = { method, path, headers: Object.entries(options.headers ?? {}).map(([name, value]) => ({ name, value })) };
    if (options.body !== undefined && options.body !== null) {
      wire.body = typeof options.body === 'string' ? new TextEncoder().encode(options.body) : options.body;
    }
    if (options.maxBytes !== undefined) wire.max_bytes = options.maxBytes;
    if (options.timeoutSecs !== undefined) wire.timeout_secs = options.timeoutSecs;
    return wire;
  }

  /**
   * @param {string} path
   * @param {LentOptions} [options]
   */
  get(path, options) {
    return this.request('GET', path, options);
  }

  /**
   * @param {string} path
   * @param {unknown} value sent as JSON
   * @param {LentOptions} [options]
   */
  postJson(path, value, options = {}) {
    return this.request('POST', path, { ...options, headers: { 'content-type': 'application/json', ...options.headers }, body: JSON.stringify(value) });
  }

  /**
   * @param {string} path
   * @param {string} contentType
   * @param {Uint8Array} data sent as it is
   * @param {LentOptions} [options]
   */
  postBytes(path, contentType, data, options = {}) {
    return this.request('POST', path, { ...options, headers: { 'content-type': contentType, ...options.headers }, body: data });
  }

  /**
   * @param {string} path
   * @param {Multipart} form
   * @param {LentOptions} [options]
   */
  postMultipart(path, form, options) {
    return this.postBytes(path, form.contentType, form.finish(), options);
  }

  /** Ends the lent HTTP; the provider owns it from `open` on. */
  close() {
    destroy(this.http);
  }
}
