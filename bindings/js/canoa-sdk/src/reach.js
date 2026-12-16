// The `host_reach` a slot call was lent, kept for the length of that call, and the calls made on it.
//
// The host lends every slot call a `host_reach` as the slot's last argument; the provider base class (`slots.js`) keeps it here for the
// call, and `host()`, `env()`, `Path`, `http` and `fetch` use it, so a provider's methods name neither the argument nor the call in
// progress. Every object this SDK makes looks the reach up when it is used, not when it is made: one made in a slot call and used when
// none is in progress says so. Nothing here imports `Path`, `Process` or the HTTP client.
import { GuatiaoError } from 'guatiao';

import { translate } from './errors.js';

/** The reach a slot call is lent, as the SDK uses it: the slots of `kinds.HostReach`, answering plain data. */
/** @typedef {Record<string, (...args: any[]) => any>} Reach */

/** @type {Reach[]} */
const stack = [];

/** @param {unknown} value */
export function isReach(value) {
  const reach = /** @type {Record<string, unknown> | null | undefined} */ (value);
  return (
    !!reach &&
    typeof reach === 'object' &&
    typeof reach.spawn === 'function' &&
    typeof reach.openTerminal === 'function' &&
    typeof reach.fetch === 'function' &&
    typeof reach.begin === 'function' &&
    typeof reach.places === 'function'
  );
}

/**
 * The `host_reach` lent to the slot call in progress.
 * @returns {Reach}
 * @throws {Error} outside a slot: at the top of a module, or in code a provider scheduled for later
 */
export function required() {
  const reach = stack[stack.length - 1];
  if (!reach) {
    throw new Error(
      'no host call in progress: host(), env() and the HTTP client work only while the host is calling one of the provider\'s slots',
    );
  }
  return reach;
}

/**
 * Whether a call is in progress.
 * @returns {boolean}
 */
export function inCall() {
  return stack.length > 0;
}

/** @param {Reach} reach @internal */
export function enter(reach) {
  stack.push(reach);
}

/** @internal */
export function leave() {
  stack.pop();
}

/**
 * Makes `reach` the current one while `body` runs: how a test calls code that uses `host()` with no host.
 * @template T
 * @param {Reach} reach
 * @param {() => T} body
 * @returns {T}
 */
export function bound(reach, body) {
  stack.push(reach);
  try {
    return body();
  } finally {
    stack.pop();
  }
}

/**
 * An answer of the reach as plain data: a `Value` the Node binding lends is read and closed, plain data stays as it is, and so does a
 * handle (an object the host hands out, which the caller destroys).
 * @param {any} value
 * @returns {any}
 */
export function plain(value) {
  if (value && typeof value === 'object' && typeof value.toJS === 'function' && typeof value.destroy !== 'function') {
    try {
      return value.toJS();
    } finally {
      if (typeof value.close === 'function') value.close();
    }
  }
  return value;
}

/**
 * `name` on the reach lent to the call in progress: its answer as plain data (or a handle), a failure as the error the SDK raises for it.
 * @param {string} name a slot of `host_reach`, in camel case
 * @param {...unknown} args
 * @returns {any}
 */
export function call(name, ...args) {
  const reach = required();
  try {
    return plain(reach[name](...args));
  } catch (error) {
    throw translate(error);
  }
}

/**
 * `name` on `handle`, an object the reach handed out (an egress): its answer as plain data (or a handle), a failure as the error the
 * SDK raises for it.
 * @param {any} handle
 * @param {string} name
 * @param {...unknown} args
 * @returns {any}
 */
export function callOn(handle, name, ...args) {
  try {
    return plain(handle[name](...args));
  } catch (error) {
    throw translate(error);
  }
}

/**
 * `body` with the failures of a handle's call translated, and a handle the call has outlived reported as a closed one.
 * @template T
 * @param {() => T} body
 * @returns {T}
 */
export function onHandle(body) {
  try {
    return body();
  } catch (error) {
    throw translate(error);
  }
}

/** @param {any} handle a handle the reach gave out */
export function destroy(handle) {
  if (!handle) return;
  const end = typeof handle.destroy === 'function' ? handle.destroy : handle.close;
  if (typeof end === 'function') {
    try {
      end.call(handle);
    } catch (error) {
      if (!(error instanceof GuatiaoError)) throw error;
    }
  }
}

/**
 * @typedef {object} ReachScope where the call in progress was made for
 * @property {string} kind `host`, `account` or `session`
 * @property {string | null} name the account's or the session's name
 * @property {string} place the place a call that names none is made in
 * @property {string} route a sentence for a log; never an address with a secret
 * @property {number} [accountHttpVersion] the origin-scoped account HTTP contract version, when offered
 */

/**
 * @typedef {object} PlaceInfo one place a call may name
 * @property {string} name `here`, or an environment's name
 * @property {string} title
 * @property {string} os
 * @property {string} arch
 * @property {'posix' | 'windows'} paths the syntax of its paths
 * @property {boolean} local
 * @property {string} state `ready`, `waiting` or `down`
 * @property {string | null} detail
 * @property {boolean} exec whether it runs programs
 * @property {boolean} files whether it has files
 * @property {boolean} terminal whether it opens terminals
 * @property {string | null} home
 * @property {string | null} cwd
 */

/**
 * @param {any} data
 * @returns {PlaceInfo}
 */
function placeOf(data) {
  return {
    name: String(data.name),
    title: String(data.title ?? data.name),
    os: String(data.os ?? ''),
    arch: String(data.arch ?? ''),
    paths: data.paths === 'windows' ? 'windows' : 'posix',
    local: Boolean(data.local ?? false),
    state: String(data.state ?? 'ready'),
    detail: data.detail ?? null,
    exec: Boolean(data.exec ?? true),
    files: Boolean(data.files ?? true),
    terminal: Boolean(data.terminal ?? false),
    home: data.home ?? null,
    cwd: data.cwd ?? null,
  };
}

/**
 * Where the call in progress was made for.
 * @returns {ReachScope}
 */
export function scope() {
  const data = call('scope');
  const scope = { kind: String(data.kind), name: data.name ?? null, place: String(data.place), route: String(data.route) };
  if (typeof data.account_http_version === 'number') {
    return { ...scope, accountHttpVersion: data.account_http_version };
  }
  return scope;
}

/**
 * Every place a call may name: `here` first, then the host's environments in its order.
 * @returns {PlaceInfo[]}
 */
export function places() {
  return (call('places') ?? []).map(placeOf);
}

/**
 * The place `name` as the reach lists it (`''` for the scope's default); `UnknownPlaceError` is the caller's to raise.
 * @param {string} name
 * @returns {PlaceInfo | undefined}
 */
export function findPlace(name) {
  const wanted = name || scope().place;
  return places().find((info) => info.name === wanted);
}

/**
 * The reach handle itself, for a call this SDK does not wrap. `undefined` outside a slot.
 * @returns {Reach | undefined}
 */
export function current() {
  return stack[stack.length - 1];
}
