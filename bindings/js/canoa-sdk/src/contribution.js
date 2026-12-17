// The `extension_contribution` and `host_daemon` kinds: what an extension gives the host besides its providers, and a process the
// host keeps for it.
//
//   export class Beacon extends ExtensionContribution {
//     static extension = 'beacon';
//     static title = 'Beacon';
//     env(request) {
//       return [EnvOp.set('BEACON_REGION', request.settings.region ?? 'home'), EnvOp.prepend('PATH', '/opt/beacon/bin')];
//     }
//     daemons() {
//       return [DaemonDecl.of('relay', 'beacon_relay', { required: true, needs: [Need.secret('token', 'The relay token', 'beacon_token')] })];
//     }
//   }
//   export class Relay extends HostDaemon {
//     static id = 'beacon_relay';
//     program() { return 'beacon-relay'; }
//     args() { return ['--listen', '127.0.0.1:0']; }
//     ready() { return Ready.line('listening on 127.0.0.1:{port}'); }
//     publishes() { return contribution({ env: [EnvOp.fromTemplate('BEACON_RELAY', '127.0.0.1:{port}')] }); }
//   }
//
// A contribution is plain data the host reads whenever its libraries or the person's `[ext.ID]` change: environment variable
// operations, settings below and above the person's canoa.cfg, values other providers read, host services and daemons, and what must be
// in place (needs). A daemon is a process the host starts when its needs are met, keeps running, restarts by a backoff and ends with
// itself; what its plan `publishes` is in force only while the process is ready. Both kinds are data calls: they start nothing that
// outlives the call.
//
// The models are plain objects with the host's own member names (`set_default`, `working_dir`, `timeout_seconds`); the functions below
// build them. The base classes ask a few small methods that each take the request and assemble the answer; override `contribution` or
// `build` to answer the whole of it at once.
import { BadValue, Unsupported } from 'guatiao';
import { Provider } from './slots.js';

import * as kinds from './kinds.js';
import { dataOf } from './model.js';

/** @typedef {'set' | 'set_default' | 'prepend' | 'append' | 'remove'} EnvAction what an operation does to its variable */
/**
 * @typedef {object} EnvOpData one operation on an environment variable. Exactly one of `value`, `secret` (the id of a secret of the host's
 * store) and `template` (text with `{secret:ID}` and, in a daemon's plan, `{port}`) unless the action removes it; never put a credential in
 * `value`.
 * @property {string} name
 * @property {EnvAction} action
 * @property {string} [value]
 * @property {string} [secret]
 * @property {string} [template]
 * @property {string[]} [scope] who sees it: `all`, `agents`, `harness:ID`, `reach`; none is `all`
 * @property {string[]} [places] where: `here`, an environment's name, `*`; none is `here`
 */
/** @typedef {{scope?: string[], places?: string[]}} EnvWhere */
/** @typedef {'setting' | 'secret' | 'unlock' | 'sign_in' | 'route'} NeedKind */
/**
 * @typedef {object} NeedData what must be in place before something starts
 * @property {string} id 1 to 64 of `a-z`, `0-9`, `_`, `.`, `-`; the host composes it with the extension's
 * @property {string} title
 * @property {NeedKind} kind
 * @property {string} target a canoa.cfg key, a secret id, the name of a locked secret store, an account id, or a network route's name
 * @property {string} [detail]
 * @property {string[]} [blocks] what stays stopped: `daemon:EXT/NAME`, `service:mail`
 * @property {boolean} [required] whether what it blocks cannot run without it
 * @property {object} [schema] a guatiao schema of the value it asks for
 * @property {object} [form] a guatiao-intake form document
 */
/** @typedef {Omit<NeedData, 'id' | 'title' | 'kind' | 'target'>} NeedMore */
/**
 * @typedef {object} ServiceDeclData a host service the extension offers
 * @property {string} name 1 to 64 of `a-z`, `0-9`, `_`, `.`, `-`
 * @property {string} kind
 * @property {string} provider its id in this library
 * @property {string} [title]
 */
/**
 * @typedef {object} DaemonDeclData a process the extension has the host keep
 * @property {string} name unique among its daemons, 1 to 64 of `a-z`, `0-9`, `_`, `.`, `-`
 * @property {string} provider the id in this library of a `HostDaemon`
 * @property {string} [title]
 * @property {NeedData[]} [needs] what must be in place before it starts
 * @property {boolean} [required] whether the host waits for it to be ready before it serves
 */
/**
 * @typedef {object} ContributionData what an extension gives the host
 * @property {EnvOpData[]} [env] operations on environment variables
 * @property {Record<string, unknown>} [defaults] settings below the person's canoa.cfg, merged as a canoa.cfg layer is
 * @property {Record<string, unknown>} [enforced] settings above it, shown read-only and refused a change
 * @property {Record<string, unknown>} [shared] values other providers read, kept under `[ext.ID]`
 * @property {ServiceDeclData[]} [services]
 * @property {DaemonDeclData[]} [daemons]
 * @property {NeedData[]} [needs] what must be in place for the extension as a whole
 */
/** @typedef {{id: string, title: string}} ContributionInfo who an extension is: `id` is the key of its `[ext.ID]` table */
/** @typedef {{os: string, arch: string, settings: Record<string, any>}} ContributeRequest `os` (`windows`, `linux`, `macos`), `arch`, and the person's own `[ext.ID]` table */
/** @typedef {{name: string, os: string, arch: string, settings: Record<string, any>}} DaemonRequest the daemon's name, the host's `os` and `arch`, and the `[ext.ID]` table of its extension */
/** @typedef {'immediately' | 'tcp' | 'line' | 'http'} Probe */
/** @typedef {{probe: Probe, port?: number, line?: string, path?: string, timeout_seconds?: number}} ReadyData */
/** @typedef {{on_failure: boolean, backoff_ms?: number[], max?: number}} RestartData */
/**
 * @typedef {object} DaemonPlanData what to run
 * @property {string} program as the system finds a command
 * @property {string[]} [args]
 * @property {EnvOpData[]} [env] beside the host's own; a value may be a secret or a template
 * @property {string} [working_dir]
 * @property {ReadyData} ready
 * @property {RestartData} restart
 * @property {number} [stop_seconds] how long it has to end after it is asked to; 0 is five
 * @property {string[]} [generate] ids of the secrets the host makes at random, once, before it starts the process
 * @property {ContributionData} publishes what is in force while it is ready; `{port}` in any text is the port it announced
 */

/** The waits, in milliseconds, before each start after a failure when a plan names none; the last repeats. */
export const DEFAULT_BACKOFF_MS = [1000, 2000, 5000, 10000, 30000, 60000];

/**
 * @param {string} name
 * @param {EnvAction} action
 * @param {EnvWhere} where
 * @param {{value?: string, secret?: string, template?: string}} text
 * @returns {EnvOpData}
 */
function op(name, action, where, text) {
  return { name, action, ...text, scope: where.scope ?? [], places: where.places ?? [] };
}

/** Operations on environment variables. */
export const EnvOp = {
  /**
   * Sets `name` to `value`.
   * @param {string} name @param {string} value @param {EnvWhere} [where]
   */
  set: (name, value, where = {}) => op(name, 'set', where, { value }),
  /**
   * Sets `name` to `value` only where nothing above has set it, the process's own environment included.
   * @param {string} name @param {string} value @param {EnvWhere} [where]
   */
  setDefault: (name, value, where = {}) => op(name, 'set_default', where, { value }),
  /**
   * Puts the entries of the path list `value` first in `name`; an entry already in it is not added twice.
   * @param {string} name @param {string} value @param {EnvWhere} [where]
   */
  prepend: (name, value, where = {}) => op(name, 'prepend', where, { value }),
  /**
   * Puts the entries of the path list `value` last in `name`.
   * @param {string} name @param {string} value @param {EnvWhere} [where]
   */
  append: (name, value, where = {}) => op(name, 'append', where, { value }),
  /**
   * Takes `name` out of the environment.
   * @param {string} name @param {EnvWhere} [where]
   */
  remove: (name, where = {}) => op(name, 'remove', where, {}),
  /**
   * `name` holding the secret `secret` of the host's store, read when a program starts and never kept in a layer.
   * @param {string} name @param {string} secret @param {EnvWhere & {action?: EnvAction}} [where]
   */
  fromSecret: (name, secret, where = {}) => op(name, where.action ?? 'set', where, { secret }),
  /**
   * `name` holding `template`: text with `{secret:ID}` and `{port}` (the port a daemon announced) in it.
   * @param {string} name @param {string} template @param {EnvWhere & {action?: EnvAction}} [where]
   */
  fromTemplate: (name, template, where = {}) => op(name, where.action ?? 'set', where, { template }),
};

/**
 * @param {string} id @param {string} title @param {NeedKind} kind @param {string} target @param {NeedMore} [more]
 * @returns {NeedData}
 */
function need(id, title, kind, target, more = {}) {
  return { id, title, kind, target, ...more };
}

/** What must be in place before something starts. `more` is `detail`, `blocks`, `required`, `schema` and `form`. */
export const Need = {
  /** A value at the canoa.cfg key `path` (dotted). @param {string} id @param {string} title @param {string} path @param {NeedMore} [more] */
  setting: (id, title, path, more) => need(id, title, 'setting', path, more),
  /** The secret `secret` in the host's store. @param {string} id @param {string} title @param {string} secret @param {NeedMore} [more] */
  secret: (id, title, secret, more) => need(id, title, 'secret', secret, more),
  /** The secret store `store` unlocked. @param {string} id @param {string} title @param {string} store @param {NeedMore} [more] */
  unlock: (id, title, store, more) => need(id, title, 'unlock', store, more),
  /** The account `account` signed in. @param {string} id @param {string} title @param {string} account @param {NeedMore} [more] */
  signIn: (id, title, account, more) => need(id, title, 'sign_in', account, more),
  /** The network route `route` usable: its provider judges its settings and finds nothing wrong. @param {string} id @param {string} title @param {string} route @param {NeedMore} [more] */
  route: (id, title, route, more) => need(id, title, 'route', route, more),
};

/** A host service the extension offers. */
export const ServiceDecl = {
  /**
   * `provider` (its id in this library) of the kind `kind`, found by `name`.
   * @param {string} name @param {string} kind @param {string} provider @param {string} [title]
   * @returns {ServiceDeclData}
   */
  of: (name, kind, provider, title) => ({ name, kind, provider, ...(title === undefined ? {} : { title }) }),
};

/** A process the extension has the host keep. */
export const DaemonDecl = {
  /**
   * `name` planned by `provider`, the id in this library of a `HostDaemon`. It stays stopped until `needs` are met; `required` has the
   * host wait for it to be ready before it serves.
   * @param {string} name @param {string} provider @param {{title?: string, needs?: NeedData[], required?: boolean}} [more]
   * @returns {DaemonDeclData}
   */
  of: (name, provider, more = {}) => ({ name, provider, ...more }),
};

/** When a daemon is ready, within `timeout_seconds` (0 is ten). */
export const Ready = {
  /** Ready once started; it has no port. @param {number} [timeout_seconds] @returns {ReadyData} */
  immediately: (timeout_seconds = 0) => ({ probe: 'immediately', timeout_seconds }),
  /** Ready when `port` accepts a connection on loopback. @param {number} port @param {number} [timeout_seconds] @returns {ReadyData} */
  tcp: (port, timeout_seconds = 0) => ({ probe: 'tcp', port, timeout_seconds }),
  /**
   * Ready when the process writes a line matching `line` to its output, in which `{port}` stands for the digits of the port it announces
   * (`listening on 127.0.0.1:{port}`); `{port}` in what the plan publishes is that port.
   * @param {string} line @param {number} [timeout_seconds] @returns {ReadyData}
   */
  line: (line, timeout_seconds = 0) => ({ probe: 'line', line, timeout_seconds }),
  /** Ready when a request for `path` on loopback at `port` is answered with a success. @param {number} port @param {string} path @param {number} [timeout_seconds] @returns {ReadyData} */
  http: (port, path, timeout_seconds = 0) => ({ probe: 'http', port, path, timeout_seconds }),
};

/** When a daemon is started again. */
export const Restart = {
  /** After a failure, by the default backoff, without end. @returns {RestartData} */
  standard: () => ({ on_failure: true, backoff_ms: [] }),
  /** Not started again. @returns {RestartData} */
  never: () => ({ on_failure: false, backoff_ms: [] }),
  /**
   * After a failure, by the waits `backoff_ms` (the last repeats), and given up on after `max` failures in a row.
   * @param {number[]} backoff_ms @param {number} [max] @returns {RestartData}
   */
  by: (backoff_ms, max) => ({ on_failure: true, backoff_ms, ...(max === undefined ? {} : { max }) }),
};

/**
 * A contribution from its parts, each optional.
 * @param {ContributionData} [parts]
 * @returns {ContributionData}
 */
export function contribution({ env = [], defaults = {}, enforced = {}, shared = {}, services = [], daemons = [], needs = [] } = {}) {
  return { env, defaults, enforced, shared, services, daemons, needs };
}

/**
 * The table that holds `value` at the dotted `path`: `nested('network.routes.x', {...})` is `{ network: { routes: { x: {...} } } }`. What
 * a `defaults`, `enforced` or `shared` table is made of.
 * @param {string} path
 * @param {unknown} value
 * @returns {Record<string, unknown>}
 */
export function nested(path, value) {
  let table = value;
  for (const name of path.split('.').reverse()) table = { [name]: table };
  return /** @type {Record<string, unknown>} */ (table);
}

/**
 * @param {unknown} request
 * @param {string} what
 * @returns {Record<string, any>}
 */
function bodyOf(request, what) {
  if (!request || typeof request !== 'object' || Array.isArray(request)) throw new BadValue(`the ${what} request is a JSON object`);
  return /** @type {Record<string, any>} */ (request);
}

/**
 * Subclass it with `static extension` (the key of `[ext.ID]`, 1 to 32 of `a-z`, `0-9`, `_`) and `static title`, and override the methods
 * for what the extension gives: `env`, `defaults`, `enforced`, `shared`, `services`, `daemons` and `needs`, each asked the
 * `ContributeRequest` and answering an array (or, for the tables, an object). A call may read through the lent reach (`host()`) and starts
 * nothing that outlives it. Override `contribution(request)` to answer a whole contribution instead.
 */
export class ExtensionContribution extends Provider {
  static kinds = [kinds.ExtensionContribution];

  /** @type {string} */ static extension;
  /** @type {string} */ static title;

  /** The description, from the static fields. @returns {ContributionInfo} */
  info() {
    const c = /** @type {typeof ExtensionContribution} */ (this.constructor);
    return { id: c.extension, title: c.title };
  }

  /** The operations on environment variables. @param {ContributeRequest} _request @returns {EnvOpData[]} */
  env(_request) {
    return [];
  }

  /** Settings below the person's canoa.cfg. @param {ContributeRequest} _request @returns {Record<string, unknown>} */
  defaults(_request) {
    return {};
  }

  /** Settings above the person's canoa.cfg, shown read-only. @param {ContributeRequest} _request @returns {Record<string, unknown>} */
  enforced(_request) {
    return {};
  }

  /** Values other providers read, kept under `[ext.ID]` in the defaults layer. @param {ContributeRequest} _request @returns {Record<string, unknown>} */
  shared(_request) {
    return {};
  }

  /** The host services the extension offers. @param {ContributeRequest} _request @returns {ServiceDeclData[]} */
  services(_request) {
    return [];
  }

  /** The processes the extension has the host keep. @param {ContributeRequest} _request @returns {DaemonDeclData[]} */
  daemons(_request) {
    return [];
  }

  /** What must be in place for the extension as a whole. @param {ContributeRequest} _request @returns {NeedData[]} */
  needs(_request) {
    return [];
  }

  /** The whole contribution, made of the methods above. @param {ContributeRequest} request @returns {ContributionData} */
  contribution(request) {
    return contribution({
      env: this.env(request),
      defaults: this.defaults(request),
      enforced: this.enforced(request),
      shared: this.shared(request),
      services: this.services(request),
      daemons: this.daemons(request),
      needs: this.needs(request),
    });
  }

  describe() {
    return dataOf(this.info());
  }

  /** @param {ContributeRequest} request */
  contribute(request) {
    return dataOf(this.contribution(/** @type {ContributeRequest} */ (bodyOf(request, 'contribute'))));
  }
}

/**
 * Subclass it, name it with `static id` (the string a `DaemonDecl` gives as its `provider`), and override `program` and whichever of the
 * others the daemon needs: `args`, `env`, `workingDir`, `ready`, `restart`, `stopSeconds`, `generate` and `publishes`. Each is asked
 * the `DaemonRequest` every time the host starts the process. A program that wants to end with the host reads its standard input, which
 * the host closes when it stops or dies. Override `build(request)` to answer a whole plan.
 */
export class HostDaemon extends Provider {
  static kinds = [kinds.HostDaemon];

  /** The program, as the operating system finds a command. @param {DaemonRequest} _request @returns {string} */
  program(_request) {
    throw new Unsupported('program is not implemented');
  }

  /** Its arguments. @param {DaemonRequest} _request @returns {string[]} */
  args(_request) {
    return [];
  }

  /** What is set in its environment beside the host's own: a value may be a secret or a template. @param {DaemonRequest} _request @returns {EnvOpData[]} */
  env(_request) {
    return [];
  }

  /** Its working folder; the host's when none. @param {DaemonRequest} _request @returns {string | undefined} */
  workingDir(_request) {
    return undefined;
  }

  /** When it is ready: at once by default. @param {DaemonRequest} _request @returns {ReadyData} */
  ready(_request) {
    return Ready.immediately();
  }

  /** When it is started again: after a failure, by the default backoff. @param {DaemonRequest} _request @returns {RestartData} */
  restart(_request) {
    return Restart.standard();
  }

  /** How long it has to end after it is asked to; 0 is five. @param {DaemonRequest} _request @returns {number} */
  stopSeconds(_request) {
    return 0;
  }

  /** The ids of the secrets the host makes at random, once, before it starts the process; hand one to it with `EnvOp.fromSecret`. @param {DaemonRequest} _request @returns {string[]} */
  generate(_request) {
    return [];
  }

  /** What is in force while the process is ready. @param {DaemonRequest} _request @returns {ContributionData} */
  publishes(_request) {
    return contribution();
  }

  /** The whole plan, made of the methods above. @param {DaemonRequest} request @returns {DaemonPlanData} */
  build(request) {
    return {
      program: this.program(request),
      args: this.args(request),
      env: this.env(request),
      working_dir: this.workingDir(request),
      ready: this.ready(request),
      restart: this.restart(request),
      stop_seconds: this.stopSeconds(request),
      generate: this.generate(request),
      publishes: this.publishes(request),
    };
  }

  /** @param {DaemonRequest} request */
  plan(request) {
    return dataOf(this.build(/** @type {DaemonRequest} */ (bodyOf(request, 'plan'))));
  }
}
