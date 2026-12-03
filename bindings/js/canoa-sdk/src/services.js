// Calling the providers the host has loaded, and the host services extensions declare, from a provider's slot.
//
//   import { host } from 'canoa-sdk/host';
//   import { MailBackendClient } from '<an extension's SDK>/consumers.js';
//
//   describe(request) {
//     for (const provider of host().providersOf(MailBackendClient)) {   // every loaded provider of `mail_backend`
//       if (provider.available()) return provider.client().describe();
//     }
//     return host().service('mail', MailBackendClient).describe();      // the provider an extension declares under `mail`
//   }
//
// Both go through what the host already offers a library: `host_reach.services()` names a service (`kind` and `provider`), and
// Guatiao's `guatiao/host` finds the provider and binds it as the kind. They use the reach lent to the slot call in progress, as
// `host()` does, and fail with "no host call in progress" outside one. What a lookup holds (the pin on another provider's library) is
// given back when the handle is collected, as Guatiao's QuickJS source does; an object a slot answered with is destroyed with
// `destroy()`.
//
// The client of a kind is written with the extension's SDK (`consumers.js`); a slot the provider left unfilled runs the kind's default
// (`Unsupported` unless the client says otherwise), and an object a slot answers is a client of its own kind.
import * as guatiaoHost from 'guatiao/host';

import * as ownKinds from './kinds.js';
import { plain, required } from './reach.js';

/** The host's lookups: Guatiao's `guatiao/host`, which a test replaces with `useHost`. */
let lookups = guatiaoHost;

/** No extension declares the service. */
export class UnknownServiceError extends Error {
  /** @param {string} message */
  constructor(message) {
    super(message);
    this.name = 'UnknownServiceError';
  }
}

/** @type {Map<string, any>} the kinds a name stands for */
const KINDS = new Map();
/** @type {Map<string, any>} the client class of a kind name */
const CLIENTS = new Map();

/**
 * Teaches `service` and `providersOf` the kinds of a generated module (`kinds.js`) and the clients of `Client` subclasses
 * (`consumers.js`) by name. An extension's SDK calls it for its own modules.
 * @param {...any} modules namespaces of modules, or client classes
 */
export function register(...modules) {
  for (const module of modules) {
    const members = typeof module === 'function' ? [module] : Object.values(module ?? {});
    for (const member of members) {
      if (typeof member === 'function' && member.prototype instanceof Client && member.kind) {
        CLIENTS.set(kindName(member.kind), member);
        KINDS.set(kindName(member.kind), member.kind);
      } else if (member && typeof member === 'object' && typeof member.name === 'string' && 'floor' in member) {
        KINDS.set(member.name, member);
      }
    }
  }
}

register(ownKinds);

/**
 * @param {any} kind a client class, a kind, or a kind's name
 * @returns {string}
 */
function kindName(kind) {
  if (typeof kind === 'string') return kind;
  if (typeof kind === 'function' && kind.prototype instanceof Client) return kindName(kind.kind);
  if (kind && typeof kind.name === 'string') return kind.name;
  throw new TypeError(`${String(kind)} is not a kind: a kind's name, a kind from a generated kinds module, or a client class`);
}

/**
 * @param {any} kind
 * @returns {any} what Guatiao binds `kind` as
 */
function protocol(kind) {
  if (typeof kind === 'function' && kind.prototype instanceof Client) return kind.kind;
  if (typeof kind !== 'string') return kind;
  const found = KINDS.get(kind);
  if (!found) {
    throw new RangeError(`no kind is known for ${JSON.stringify(kind)}: import the SDK of the extension that defines it, or pass the kind`);
  }
  return found;
}

/**
 * Replaces Guatiao's lookups (`providers`, `get`, `bind`), which need a host that loaded the code: how a test calls this module.
 * @param {typeof guatiaoHost | undefined} replacement `undefined` puts Guatiao's back
 */
export function useHost(replacement) {
  lookups = replacement ?? guatiaoHost;
}

/** A provider of one kind, called. Subclass it with a static `kind` (a generated kind) to write the slots' signatures. */
export class Client {
  /** @type {any} */ static kind;

  /**
   * @param {any} remote Guatiao's handle on the provider's table or object
   */
  constructor(remote) {
    this.remote = remote;
  }

  /**
   * Whether the provider fills the slot (one it does not fill runs the kind's default).
   * @param {string} slot
   * @returns {boolean}
   */
  has(slot) {
    return typeof this.remote.has === 'function' ? Boolean(this.remote.has(slot)) : true;
  }

  /**
   * Calls `slot` (its JavaScript name). `withReach` says its last argument is the `host_reach` lent to the call in progress, which is given.
   * @param {string} slot
   * @param {boolean} withReach
   * @param {...any} args
   * @returns {any}
   */
  invoke(slot, withReach, ...args) {
    const given = withReach ? [...args, required()] : args;
    const fallback = /** @type {any} */ (this)[`default${slot[0].toUpperCase()}${slot.slice(1)}`];
    if (typeof fallback === 'function' && !this.has(slot)) return fallback.apply(this, args);
    const answer = this.remote[slot](...given);
    return this.answered(answer);
  }

  /**
   * @param {any} answer
   * @returns {any}
   */
  answered(answer) {
    if (answer && typeof answer.destroy === 'function' && answer.kind) {
      const made = CLIENTS.get(answer.kind.name) ?? Client;
      return new made(answer);
    }
    return plain(answer);
  }
}

/** A provider the host has loaded: what it declares, and whether it can run. `client()` calls it. */
export class LoadedProvider {
  /**
   * @param {any} view
   * @param {any} kind the kind it was listed for, if any
   */
  constructor(view, kind) {
    this.view = view;
    this.kind = kind;
  }

  /** The id the host files it under. @returns {string} */
  get key() {
    return this.view.key;
  }

  /** The kinds it serves. @returns {string[]} */
  get kinds() {
    return [...this.view.kinds];
  }

  get displayName() {
    return this.view.displayName;
  }

  get version() {
    return this.view.version;
  }

  /**
   * @param {any} kind
   * @returns {boolean}
   */
  serves(kind) {
    return this.kinds.includes(kindName(kind));
  }

  /** Why it cannot run here, or `undefined`; asked of the provider each time. @returns {string | undefined} */
  whyNot() {
    return this.view.whyNot() ?? undefined;
  }

  available() {
    return this.whyNot() === undefined;
  }

  /**
   * The provider as `kind` (a client class, a kind, or a kind's name); the kind it was listed for when none is given.
   * @param {any} [kind]
   * @returns {any} a client of the kind: an extension's `consumers.js` class when it has one
   */
  client(kind) {
    const wanted = kind ?? this.kind;
    if (wanted === undefined) throw new TypeError(`${this.key}: name the kind to call it as`);
    return bindClient(this.view, wanted);
  }
}

/**
 * @param {any} view
 * @param {any} kind
 * @returns {any}
 */
function bindClient(view, kind) {
  const remote = lookups.bind(view, protocol(kind));
  const Made = typeof kind === 'function' && kind.prototype instanceof Client ? kind : (CLIENTS.get(kindName(kind)) ?? Client);
  return new Made(remote);
}

/**
 * Every provider the host has loaded that serves `kind`, in the host's order, those that cannot run here included (ask
 * `available()`).
 * @param {any} kind a client class, a kind, or a kind's name
 * @returns {LoadedProvider[]}
 */
export function providersOf(kind) {
  required();
  return lookups.providers(protocol(kind)).map((view) => new LoadedProvider(view, kind));
}

/**
 * The host services extensions declare, as the host chose them: `name`, `kind`, `provider`, `title` and `extension` of each.
 * @returns {Array<{name: string, kind: string, provider: string, title?: string | null, extension: string}>}
 */
export function services() {
  return plain(required().services());
}

/**
 * The provider the extension declares under `name`, bound as `kind` (a client class, a kind, or a kind's name; the kind the
 * service declares when none is given). `UnknownServiceError` when no extension declares `name`; `TypeError` when the service is of
 * another kind.
 * @param {string} name
 * @param {any} [kind]
 * @returns {any} a client of the kind: an extension's `consumers.js` class when it has one
 */
export function service(name, kind) {
  const lent = required();
  /** @type {any} */
  let offer;
  try {
    offer = plain(lent.service(name));
  } catch (error) {
    const text = String(/** @type {any} */ (error)?.message ?? error);
    if (text.startsWith('not_found') || /** @type {any} */ (error)?.name === 'NotFound') {
      throw new UnknownServiceError(`no service ${name}`);
    }
    throw error;
  }
  const wanted = kind ?? offer.kind;
  if (kindName(wanted) !== offer.kind) throw new TypeError(`the service ${name} is a ${offer.kind}, not a ${kindName(wanted)}`);
  let view;
  try {
    view = lookups.get(offer.provider);
  } catch (error) {
    throw new UnknownServiceError(`the service ${name} names a provider the host does not have: ${String(/** @type {any} */ (error)?.message ?? error)}`);
  }
  return bindClient(view, wanted);
}

/** The host has no loaded provider of that id, or it does not serve the kind. */
export class UnknownProviderError extends Error {
  /** @param {string} message */
  constructor(message) {
    super(message);
    this.name = 'UnknownProviderError';
  }
}

/**
 * The loaded provider `id`, bound as `kind` (a client class, a kind, or a kind's name). `UnknownProviderError` when the host has no
 * such provider or it does not serve `kind`. An egress is not found this way: the host gives those out by `host().egress(id)`, for
 * the scope of the call.
 * @param {any} kind
 * @param {string} id
 * @returns {any} a client of the kind: an extension's `consumers.js` class when it has one
 */
export function provider(kind, id) {
  required();
  const wanted = kindName(kind);
  let view;
  try {
    view = lookups.get(id);
  } catch (error) {
    throw new UnknownProviderError(`the host has no provider ${id}: ${String(/** @type {any} */ (error)?.message ?? error)}`);
  }
  if (!Array.from(view.kinds ?? []).includes(wanted)) throw new UnknownProviderError(`the provider ${id} does not serve ${wanted}`);
  return bindClient(view, kind);
}
