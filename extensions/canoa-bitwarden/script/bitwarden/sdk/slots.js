// The base of every provider class of this SDK: it keeps the `host_reach` a slot call is lent for the length of that call.
//
// The host passes the reach as the slot's last argument. A provider's method that does not name it never sees it: the base removes it
// before the author's code runs (a method with a parameter for every argument, the reach too, is handed it as it is), and
// `host()`, `env()`, `http` and `fetch` find it through `./reach.js`. Guatiao builds each provider class once and looks a slot up on
// its prototype when the host calls it, so the base wraps the prototype's methods when the provider is built.
import { Provider } from 'guatiao/provide';

import { enter, isReach, leave } from './reach.js';
import { dropTimers, runDue } from './timers.js';

const WRAPPED = Symbol.for('canoa.reach.slot');
let depth = 0;

/**
 * @param {(...args: any[]) => any} method
 * @returns {(this: unknown, ...args: any[]) => any}
 */
function wrap(method) {
  /** @this {unknown} @param {...any} args */
  const wrapped = function (...args) {
    const last = args[args.length - 1];
    if (!isReach(last)) return method.apply(this, args);
    enter(last);
    depth += 1;
    try {
      return method.apply(this, method.length >= args.length ? args : args.slice(0, -1));
    } finally {
      try {
        if (depth === 1) runDue();
      } finally {
        depth -= 1;
        if (depth === 0) dropTimers();
        leave();
      }
    }
  };
  Object.defineProperty(wrapped, 'name', { value: method.name, configurable: true });
  Object.defineProperty(wrapped, 'length', { value: method.length, configurable: true });
  Object.defineProperty(wrapped, WRAPPED, { value: true });
  return wrapped;
}

/**
 * Wraps the methods of `prototype` and of the classes between it and this base.
 * @param {object} prototype
 */
function wrapSlots(prototype) {
  for (let at = prototype; at && at !== CanoaProvider.prototype && at !== Object.prototype; at = Object.getPrototypeOf(at)) {
    for (const name of Object.getOwnPropertyNames(at)) {
      if (name === 'constructor') continue;
      const descriptor = Object.getOwnPropertyDescriptor(at, name);
      const method = descriptor?.value;
      if (typeof method !== 'function' || method[WRAPPED]) continue;
      Object.defineProperty(at, name, { ...descriptor, value: wrap(method) });
    }
  }
}

/**
 * The class every SDK base class extends. Subclass those, not this one.
 */
export class CanoaProvider extends Provider {
  /** @param {...any} args */
  constructor(...args) {
    super(.../** @type {[]} */ (args));
    wrapSlots(Object.getPrototypeOf(this));
  }
}

export { CanoaProvider as Provider };
