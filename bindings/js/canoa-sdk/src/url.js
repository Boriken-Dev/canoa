// `URL` and `URLSearchParams` for an engine that has neither (QuickJS). They follow the WHATWG URL Standard for the cases a provider meets:
// absolute and relative `http(s)`/`ws(s)`/`ftp`/`file` addresses (userinfo, a port, dot segments, percent-encoding of what may not
// stand), and other schemes as an opaque path. Not here: internationalised host names (a non-ASCII host is refused), IPv6 zone and
// IPv4 number forms, and the setters of `protocol` and `host`. Where the engine has its own `URL` the SDK uses that one.

/** @type {Record<string, string>} the default port of each special scheme (`''` for none) */
const SPECIAL = { 'http:': '80', 'https:': '443', 'ws:': '80', 'wss:': '443', 'ftp:': '21', 'file:': '' };

const HEX = '0123456789ABCDEF';

/**
 * @param {string} text
 * @param {(code: number) => boolean} keep whether a byte stays as it is
 */
function percent(text, keep) {
  const bytes = new TextEncoder().encode(text);
  let out = '';
  for (const byte of bytes) {
    out += keep(byte) ? String.fromCharCode(byte) : `%${HEX[byte >> 4]}${HEX[byte & 15]}`;
  }
  return out;
}

/** @param {number} c */
const alnum = (c) => (c >= 48 && c <= 57) || (c >= 65 && c <= 90) || (c >= 97 && c <= 122);
/** @param {number} c */
const keepPath = (c) => c > 32 && c < 127 && ![34, 35, 60, 62, 63, 96, 123, 125].includes(c);
/** @param {number} c */
const keepQuery = (c) => c > 32 && c < 127 && ![34, 35, 60, 62].includes(c);
/** @param {number} c */
const keepFragment = (c) => c > 32 && c < 127 && ![34, 60, 62, 96].includes(c);
/** @param {number} c */
const keepUserinfo = (c) => c > 32 && c < 127 && ![34, 35, 47, 58, 59, 60, 61, 62, 63, 64, 91, 92, 93, 94, 96, 123, 124, 125].includes(c);
/** @param {number} c */
const keepForm = (c) => alnum(c) || c === 42 || c === 45 || c === 46 || c === 95;

/** @param {string} text */
function formDecode(text) {
  const bytes = [];
  const source = new TextEncoder().encode(text.replace(/\+/g, ' '));
  for (let i = 0; i < source.length; i += 1) {
    const c = source[i];
    const hi = c === 37 ? parseInt(String.fromCharCode(source[i + 1] ?? 0, source[i + 2] ?? 0), 16) : NaN;
    if (c === 37 && !Number.isNaN(hi) && i + 2 < source.length + 0) {
      bytes.push(hi);
      i += 2;
    } else {
      bytes.push(c);
    }
  }
  return new TextDecoder().decode(new Uint8Array(bytes));
}

/** @param {string} text */
const formEncode = (text) => percent(text, keepForm).replace(/%20/g, '+');

const SYMBOL_LINK = Symbol('canoa.url.link');

/** The name and value pairs of a query, as `application/x-www-form-urlencoded`. */
export class URLSearchParams {
  /** @type {[string, string][]} */
  #list = [];
  /** @type {(() => void) | null} */
  [SYMBOL_LINK] = null;

  /** @param {string | Record<string, string> | Iterable<[string, string]> | URLSearchParams} [init] */
  constructor(init = '') {
    if (init instanceof URLSearchParams) {
      this.#list = init.#list.map(([k, v]) => [k, v]);
    } else if (typeof init === 'string') {
      this.#parse(init);
    } else if (init && typeof (/** @type {any} */ (init)[Symbol.iterator]) === 'function') {
      for (const pair of /** @type {Iterable<[string, string]>} */ (init)) {
        const items = [...pair];
        if (items.length !== 2) throw new TypeError('a search parameter is a name and a value');
        this.#list.push([String(items[0]), String(items[1])]);
      }
    } else if (init && typeof init === 'object') {
      for (const [k, v] of Object.entries(init)) this.#list.push([k, String(v)]);
    }
  }

  /** @param {string} text */
  #parse(text) {
    this.#list = [];
    const body = text.startsWith('?') ? text.slice(1) : text;
    for (const part of body.split('&')) {
      if (!part) continue;
      const at = part.indexOf('=');
      const name = at < 0 ? part : part.slice(0, at);
      const value = at < 0 ? '' : part.slice(at + 1);
      this.#list.push([formDecode(name), formDecode(value)]);
    }
  }

  /** @param {string} text @internal */
  reset(text) {
    this.#parse(text);
  }

  #changed() {
    this[SYMBOL_LINK]?.();
  }

  get size() {
    return this.#list.length;
  }

  /**
   * @param {string} name
   * @param {string} value
   */
  append(name, value) {
    this.#list.push([String(name), String(value)]);
    this.#changed();
  }

  /** @param {string} name */
  delete(name) {
    this.#list = this.#list.filter(([k]) => k !== name);
    this.#changed();
  }

  /** @param {string} name */
  get(name) {
    return this.#list.find(([k]) => k === name)?.[1] ?? null;
  }

  /** @param {string} name */
  getAll(name) {
    return this.#list.filter(([k]) => k === name).map(([, v]) => v);
  }

  /** @param {string} name */
  has(name) {
    return this.#list.some(([k]) => k === name);
  }

  /**
   * @param {string} name
   * @param {string} value
   */
  set(name, value) {
    const at = this.#list.findIndex(([k]) => k === name);
    if (at < 0) {
      this.#list.push([String(name), String(value)]);
    } else {
      this.#list[at] = [String(name), String(value)];
      this.#list = this.#list.filter(([k], i) => k !== name || i === at);
    }
    this.#changed();
  }

  sort() {
    this.#list.sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0));
    this.#changed();
  }

  /** @param {(value: string, name: string, params: URLSearchParams) => void} callback */
  forEach(callback) {
    for (const [k, v] of this.#list) callback(v, k, this);
  }

  entries() {
    return this.#list.map(([k, v]) => /** @type {[string, string]} */ ([k, v]))[Symbol.iterator]();
  }

  keys() {
    return this.#list.map(([k]) => k)[Symbol.iterator]();
  }

  values() {
    return this.#list.map(([, v]) => v)[Symbol.iterator]();
  }

  [Symbol.iterator]() {
    return this.entries();
  }

  toString() {
    return this.#list.map(([k, v]) => `${formEncode(k)}=${formEncode(v)}`).join('&');
  }
}

/** @param {string} path the path of a special scheme's address, with `/` separators */
function normalisePath(path) {
  const out = [];
  const parts = path.split('/');
  for (let i = 0; i < parts.length; i += 1) {
    const part = parts[i];
    const last = i === parts.length - 1;
    const lower = part.toLowerCase();
    if (lower === '..' || lower === '.%2e' || lower === '%2e.' || lower === '%2e%2e') {
      if (out.length > 1) out.pop();
      if (last) out.push('');
    } else if (lower === '.' || lower === '%2e') {
      if (last) out.push('');
    } else {
      out.push(part);
    }
  }
  const joined = out.join('/');
  return joined.startsWith('/') ? joined : `/${joined}`;
}

/**
 * @typedef {{ protocol: string, username: string, password: string, hostname: string, port: string, pathname: string, search: string,
 *   hash: string, opaque: boolean }} Parts
 */

/**
 * @param {string} rest what follows the scheme
 * @param {string} protocol
 * @returns {Parts | null}
 */
function parseHierarchical(rest, protocol) {
  const special = protocol in SPECIAL;
  let hash = '';
  let search = '';
  const h = rest.indexOf('#');
  if (h >= 0) {
    hash = rest.slice(h);
    rest = rest.slice(0, h);
  }
  const q = rest.indexOf('?');
  if (q >= 0) {
    search = rest.slice(q);
    rest = rest.slice(0, q);
  }
  /** @type {Parts} */
  const parts = { protocol, username: '', password: '', hostname: '', port: '', pathname: '', search: '', hash: '', opaque: false };
  const slashes = protocol === 'file:' ? (/^[/\\]{2}/.test(rest) ? 2 : 0) : special ? /^[/\\]*/.exec(rest)?.[0].length ?? 0 : rest.startsWith('//') ? 2 : 0;
  if (slashes > 0 || (special && protocol !== 'file:')) {
    let authority = rest.slice(slashes);
    const end = authority.search(special ? /[/\\]/ : /\//);
    const path = end < 0 ? '' : authority.slice(end);
    authority = end < 0 ? authority : authority.slice(0, end);
    const at = authority.lastIndexOf('@');
    if (at >= 0) {
      const userinfo = authority.slice(0, at);
      authority = authority.slice(at + 1);
      const colon = userinfo.indexOf(':');
      parts.username = percent(colon < 0 ? userinfo : userinfo.slice(0, colon), keepUserinfo);
      parts.password = colon < 0 ? '' : percent(userinfo.slice(colon + 1), keepUserinfo);
    }
    const port = /:(\d*)$/.exec(authority);
    if (port && !authority.endsWith(']')) {
      authority = authority.slice(0, port.index);
      if (port[1] !== '') {
        const number = Number(port[1]);
        if (number > 65535) return null;
        parts.port = String(number) === SPECIAL[protocol] ? '' : String(number);
      }
    } else if (/:[^\]]*$/.test(authority) && !authority.startsWith('[')) {
      return null;
    }
    if (/[\s<>^|%]/.test(authority) || /[^\x00-\x7f]/.test(authority)) return null;
    parts.hostname = authority.toLowerCase();
    if (special && protocol !== 'file:' && parts.hostname === '') return null;
    rest = path;
  }
  const slashed = special ? rest.replace(/\\/g, '/') : rest;
  parts.pathname = special || slashed.startsWith('/') ? normalisePath(percent(slashed, (c) => keepPath(c) || c === 37)) : percent(slashed, (c) => keepPath(c) || c === 37);
  if (special && parts.pathname === '') parts.pathname = '/';
  parts.search = percent(search, (c) => keepQuery(c) || c === 37);
  parts.hash = percent(hash, (c) => keepFragment(c) || c === 37);
  return parts;
}

/**
 * @param {string} input
 * @param {Parts | null} base
 * @returns {Parts | null}
 */
function parse(input, base) {
  const text = input.replace(/[\t\n\r]/g, '').trim();
  const scheme = /^([a-zA-Z][a-zA-Z0-9+.-]*):/.exec(text);
  if (scheme) {
    const protocol = `${scheme[1].toLowerCase()}:`;
    const rest = text.slice(scheme[0].length);
    // `http:path` with a base of the same scheme is relative; an absolute form has its authority.
    if (!(protocol in SPECIAL) && !rest.startsWith('//') && !rest.startsWith('/')) {
      const h = rest.indexOf('#');
      const q = rest.indexOf('?');
      const cut = [h, q].filter((n) => n >= 0).sort((a, b) => a - b)[0] ?? rest.length;
      return {
        protocol,
        username: '',
        password: '',
        hostname: '',
        port: '',
        pathname: percent(rest.slice(0, cut), (c) => c > 32 && c < 127),
        search: q >= 0 && (h < 0 || q < h) ? percent(rest.slice(q, h >= 0 ? h : undefined), keepQuery) : '',
        hash: h >= 0 ? percent(rest.slice(h), keepFragment) : '',
        opaque: true,
      };
    }
    if (base && protocol === base.protocol && protocol in SPECIAL && !/^[/\\]/.test(rest)) return resolve(rest, base);
    return parseHierarchical(rest, protocol);
  }
  if (!base) return null;
  if (base.opaque) return text.startsWith('#') ? { ...base, hash: percent(text, keepFragment) } : null;
  return resolve(text, base);
}

/**
 * @param {string} text a reference without a scheme
 * @param {Parts} base
 * @returns {Parts | null}
 */
function resolve(text, base) {
  const special = base.protocol in SPECIAL;
  if (/^[/\\]{2}/.test(text) && (special || text.startsWith('//'))) return parseHierarchical(text, base.protocol);
  if (text === '') return { ...base, hash: '' };
  if (text.startsWith('#')) return { ...base, hash: percent(text, keepFragment) };
  if (text.startsWith('?')) {
    const h = text.indexOf('#');
    const query = h < 0 ? text : text.slice(0, h);
    return {
      ...base,
      search: percent(query, (c) => keepQuery(c) || c === 37),
      hash: h < 0 ? '' : percent(text.slice(h), keepFragment),
    };
  }
  const authority = `${base.username ? `${base.username}${base.password ? `:${base.password}` : ''}@` : ''}${base.hostname}${base.port ? `:${base.port}` : ''}`;
  let path = text;
  if (!(special ? /^[/\\]/ : /^\//).test(text)) {
    const directory = base.pathname.slice(0, base.pathname.lastIndexOf('/') + 1);
    path = `${directory}${text}`;
  }
  const out = parseHierarchical(`//${authority}${path}`, base.protocol);
  return out;
}

const PARTS = Symbol('canoa.url.parts');

/** A parsed address. */
export class URL {
  /** @type {Parts} */
  [PARTS];
  #params;

  /**
   * @param {string | URL} input
   * @param {string | URL} [base]
   */
  constructor(input, base) {
    let from = null;
    if (base !== undefined) {
      from = parse(String(base), null);
      if (!from) throw new TypeError(`Invalid base URL: ${String(base)}`);
    }
    const parts = parse(String(input), from);
    if (!parts) throw new TypeError(`Invalid URL: ${String(input)}`);
    this[PARTS] = parts;
    this.#params = new URLSearchParams(parts.search);
    this.#params[SYMBOL_LINK] = () => {
      const text = this.#params.toString();
      this[PARTS].search = text ? `?${text}` : '';
    };
  }

  /**
   * @param {string | URL} input
   * @param {string | URL} [base]
   */
  static canParse(input, base) {
    try {
      new URL(input, base);
      return true;
    } catch {
      return false;
    }
  }

  get protocol() {
    return this[PARTS].protocol;
  }

  get username() {
    return this[PARTS].username;
  }

  get password() {
    return this[PARTS].password;
  }

  get hostname() {
    return this[PARTS].hostname;
  }

  get port() {
    return this[PARTS].port;
  }

  get host() {
    return this[PARTS].hostname + (this[PARTS].port ? `:${this[PARTS].port}` : '');
  }

  get origin() {
    const p = this[PARTS];
    return p.protocol in SPECIAL && p.protocol !== 'file:' ? `${p.protocol}//${this.host}` : 'null';
  }

  get pathname() {
    return this[PARTS].pathname;
  }

  set pathname(value) {
    const special = this[PARTS].protocol in SPECIAL;
    const text = String(value);
    this[PARTS].pathname = special ? normalisePath(percent(text.replace(/\\/g, '/'), (c) => keepPath(c) || c === 37)) : percent(text, (c) => keepPath(c) || c === 37);
  }

  get search() {
    return this[PARTS].search === '?' ? '' : this[PARTS].search;
  }

  set search(value) {
    const text = String(value);
    this[PARTS].search = text === '' || text === '?' ? '' : percent(text.startsWith('?') ? text : `?${text}`, (c) => keepQuery(c) || c === 37);
    this.#params.reset(this[PARTS].search);
  }

  get hash() {
    return this[PARTS].hash === '#' ? '' : this[PARTS].hash;
  }

  set hash(value) {
    const text = String(value);
    this[PARTS].hash = text === '' || text === '#' ? '' : percent(text.startsWith('#') ? text : `#${text}`, keepFragment);
  }

  get searchParams() {
    return this.#params;
  }

  get href() {
    const p = this[PARTS];
    if (p.opaque) return `${p.protocol}${p.pathname}${p.search}${p.hash}`;
    const userinfo = p.username || p.password ? `${p.username}${p.password ? `:${p.password}` : ''}@` : '';
    const authority = p.hostname !== '' || p.protocol in SPECIAL || userinfo ? `//${userinfo}${this.host}` : '';
    return `${p.protocol}${authority}${p.pathname}${p.search}${p.hash}`;
  }

  set href(value) {
    const parts = parse(String(value), null);
    if (!parts) throw new TypeError(`Invalid URL: ${String(value)}`);
    this[PARTS] = parts;
    this.#params.reset(parts.search);
  }

  toString() {
    return this.href;
  }

  toJSON() {
    return this.href;
  }
}
