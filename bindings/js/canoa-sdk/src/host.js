// `host()` and `env(name)`: a place the host reaches, as an object with `path()`, `run()`, `spawn()` and `info()`.
//
//   const out = host().run(['git', 'rev-parse', 'HEAD'], { cwd: '/work', text: true }).stdout;
//   const notes = env().path('/work/notes.txt');          // the session's environment
//   notes.writeText('kept');
//
// `host().service(name, kind)`, `host().services()` and `host().providersOf(kind)` find what other providers and extensions offer
// (`services.js`).
//
// A `Host` holds no reach: it looks the one lent to the call in progress up each time it runs something, so one made in a slot call is
// useful in the next and raises "no host call in progress" where there is none.
import { UnknownPlaceError } from './errors.js';
import { Path } from './path.js';
import { run, spawn } from './process.js';
import { egress } from './egress.js';
import { readSecret } from './held_secret.js';
import { findPlace, places, scope } from './reach.js';
import { provider, providersOf, service, services } from './services.js';

/**
 * @typedef {object} HostInfo what a place says of itself
 * @property {'posix' | 'windows'} osFamily the syntax of its paths
 * @property {string | null} osName `linux`, `windows`, `macos`, ...
 * @property {string | null} architecture `x86_64`, `aarch64`, ...
 */

/** One place: this machine (`host()`) or an environment (`env(name)`). */
export class Host {
  #info;

  /**
   * @param {import('./reach.js').PlaceInfo} info
   * @internal
   */
  constructor(info) {
    this.#info = info;
  }

  /** The place's name: `here`, or the environment's. */
  get name() {
    return this.#info.name;
  }

  /** What the reach said of the place when this host was made. */
  get place() {
    return this.#info;
  }

  /** @returns {'sh' | 'cmd'} what runs a script in this place */
  #shell() {
    return this.#info.paths === 'windows' ? 'cmd' : 'sh';
  }

  /**
   * A path in this place; the segments are joined as `pathlib` joins them.
   * @param {...(string | Path)} segments
   * @returns {Path}
   */
  path(...segments) {
    return new Path(this.#info.name, this.#info.paths, ...segments);
  }

  /**
   * Runs a command to its end here. An array is the program and its arguments (never through a shell); a string is a script the place's
   * shell (`sh`, or `cmd` on Windows) runs. Raises `CalledProcessError` for a status other than 0 unless `check` is `false`, and
   * `TimeoutExpired` (after killing the program) past `timeout` seconds.
   * @param {string | readonly unknown[]} command
   * @param {import('./process.js').RunOptions} [options]
   */
  run(command, options) {
    return run(this.#info.name, command, options, this.#shell());
  }

  /**
   * Starts a program here and keeps it: read, write, wait for it. Used within the slot call that started it, since the host ends a
   * program still running when the call returns. `terminal: true` runs it on a terminal, which needs a program (an array).
   * @param {string | readonly unknown[]} [command]
   * @param {import('./process.js').SpawnOptions} [options]
   */
  spawn(command, options) {
    return spawn(this.#info.name, command, options, this.#shell());
  }

  /**
   * The host services extensions declare, as the host chose them (`name`, `kind`, `provider`, `title`, `extension`). These and the two
   * below are the host's, whichever place this object names.
   * @returns {ReturnType<typeof services>}
   */
  services() {
    return services();
  }

  /**
   * The provider the extension declares under `name`, bound as `kind` (a client class, a kind, or a kind's name).
   * @param {string} name
   * @param {any} [kind]
   * @returns {any} a client of the kind
   */
  service(name, kind) {
    return service(name, kind);
  }

  /**
   * Every provider the host has loaded that serves `kind`, those that cannot run here included.
   * @param {any} kind a client class, a kind, or a kind's name
   * @returns {import('./services.js').LoadedProvider[]}
   */
  providersOf(kind) {
    return providersOf(kind);
  }

  /**
   * The egress `id` (`egress.js`): one route of the host, to send requests by. No id is the route the call's scope uses. The host decides
   * which ones the call may have; `UnknownEgressError` for one it will not give. Like the services, it is the call's, whichever place
   * this object names.
   * @param {string} [id]
   * @returns {import('./egress.js').Egress}
   */
  egress(id) {
    return egress(id);
  }

  /**
   * The value of the secret `id` of the host's store, for the call in progress. The host decides which ones the call may read:
   * `UnknownSecretError` for one it will not give, the same as for one the store does not hold; `SecretUnavailableError` when the
   * store is locked or did not answer. Like the services, it is the call's, whichever place this object names.
   * @param {string} id
   * @returns {string}
   */
  secret(id) {
    return readSecret(id);
  }

  /**
   * The loaded provider `id`, bound as `kind` (a client class, a kind, or a kind's name); `UnknownProviderError` when there is none
   * or it does not serve the kind.
   * @param {any} kind
   * @param {string} id
   * @returns {any}
   */
  provider(kind, id) {
    return provider(kind, id);
  }

  /** @returns {HostInfo} */
  info() {
    return { osFamily: this.#info.paths, osName: this.#info.os || null, architecture: this.#info.arch || null };
  }
}

/** @type {Map<string, Host>} */
const hosts = new Map();

/**
 * The host of the place `name` (`''` for the scope's default); one per place, made at the first use.
 * @param {string} name
 * @returns {Host}
 */
function open(name) {
  const info = findPlace(name);
  if (!info) throw new UnknownPlaceError(`this host has no environment ${name || scope().place}`);
  let found = hosts.get(info.name);
  if (!found) {
    found = new Host(info);
    hosts.set(info.name, found);
  }
  return found;
}

/** Drops the hosts made so far, so the next `host()` or `env()` describes its place again (a test that changes what the reach says). */
export function forgetHosts() {
  hosts.clear();
}

/** This machine. Always `here`, even when the session runs elsewhere. */
export function host() {
  return open('here');
}

/**
 * The environment `name`; without a name, the one the call's scope runs in (the session's). `UnknownPlaceError` when the host has no
 * such environment.
 * @param {string} [name]
 */
export function env(name) {
  return open(name ?? '');
}

export { egress, places, provider, providersOf, readSecret, scope, service, services };
