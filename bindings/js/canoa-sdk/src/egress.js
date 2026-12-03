// `host().egress(id?)`: one route of the host, for requests that must leave by it.
//
//   const corp = host().egress('corp');                       // an id the person's configuration shares with this provider
//   const reply = corp.http.get('https://intranet.example/list.json');
//   const own = host().egress();                              // the route the call's scope uses: the same as `http` and `fetch`
//
// The host decides which routes the call may have. The one the scope uses is always there (no id, or its own id); any other is there
// only when `[network.routes.ID] share_with` names the scope, and one that is not answers `UnknownEgressError`, as one the host does
// not have does. A route that does not open raises `ConnectionError` and nothing is sent: no request falls back to a direct one.
//
// An egress lasts as long as the slot call it was made in. `close()` lets go of it sooner.
import { UnknownEgressError, translate } from './errors.js';
import { open, request } from './http.js';
import { call, destroy, plain } from './reach.js';
import { fetchBy } from './web.js';

/**
 * @typedef {object} EgressInfo
 * @property {string} id the route's name; empty for a scope that uses the host's network as it stands
 * @property {string} title
 * @property {string} route where requests leave by, in a sentence: never an address with a secret
 */

/** One route of the host. `http.get/post/request/open` and `fetch` leave by it alone. */
export class Egress {
  #handle;
  #info;

  /**
   * @param {any} handle the object the host's reach handed out
   * @param {EgressInfo} info
   * @internal
   */
  constructor(handle, info) {
    this.#handle = handle;
    this.#info = info;
  }

  /** The route's name. */
  get id() {
    return this.#info.id;
  }

  /** What a person calls it. */
  get title() {
    return this.#info.title;
  }

  /** Where requests leave by, as a sentence. */
  get route() {
    return this.#info.route;
  }

  /** The client of `http.js` (`request`, `get`, `post`, `open`), sending by this route. */
  get http() {
    const via = this.#live();
    return {
      /** @type {typeof import('./http.js').http.request} */
      request: /** @type {any} */ ((/** @type {string} */ method, /** @type {string | URL} */ url, /** @type {any} */ init) => request(method, url, init ?? {}, via)),
      /** @type {typeof import('./http.js').http.get} */
      get: /** @type {any} */ ((/** @type {string | URL} */ url, /** @type {any} */ init) => request('GET', url, init ?? {}, via)),
      /** @type {typeof import('./http.js').http.post} */
      post: /** @type {any} */ ((/** @type {string | URL} */ url, /** @type {any} */ body, /** @type {any} */ init) => request('POST', url, { ...init, body }, via)),
      open: (/** @type {string} */ method, /** @type {string | URL} */ url, /** @type {any} */ init) => open(method, url, init ?? {}, via),
    };
  }

  /**
   * The standard's `fetch`, sending by this route.
   * @param {Parameters<typeof import('./web.js').fetch>[0]} input
   * @param {Parameters<typeof import('./web.js').fetch>[1]} [init]
   * @returns {ReturnType<typeof import('./web.js').fetch>}
   */
  fetch(input, init) {
    return fetchBy(this.#live(), input, init ?? {});
  }

  /** Lets go of the egress before the call ends. A request made after raises. */
  close() {
    const handle = this.#handle;
    this.#handle = null;
    destroy(handle);
  }

  #live() {
    if (this.#handle === null) throw new UnknownEgressError(`the egress ${this.#info.id || '(own)'} is closed`);
    return this.#handle;
  }
}

/**
 * The egress `id` for the call in progress; none names the one the call's scope uses. `UnknownEgressError` when the host will not give
 * it: it has no such route, or the person did not share it with this call's scope.
 * @param {string} [id]
 * @returns {Egress}
 */
export function egress(id = '') {
  /** @type {any} */
  let handle;
  try {
    handle = call('egress', id);
  } catch (error) {
    const text = String(/** @type {any} */ (error)?.message ?? error);
    if (/** @type {any} */ (error)?.code === 'ENOENT' || /^no egress /.test(text)) throw new UnknownEgressError(text);
    throw error;
  }
  try {
    return new Egress(handle, plain(handle.describe()));
  } catch (error) {
    destroy(handle);
    throw translate(error);
  }
}
