// Waiting and timers for a provider, where the engine has no event loop.
//
// A slot's call runs to its end before anything else of the script runs, so a timer cannot fire between calls. `sleep(ms)` waits inside
// the call; the SDK's `setTimeout` keeps a list that is run whenever the call waits (`sleep`, a program's `wait`, a reply's `read`) and
// once more when the call returns, and a timer that is not due then is dropped. Under Node the global `setTimeout` is left alone.
import { yieldCalls } from './wait.js';


/** @typedef {{ id: number, due: number, run: () => void, every: number | null }} Timer */

/** @type {Timer[]} */
let pending = [];
let counter = 0;

/** The time, in milliseconds, from any fixed point. */
export function now() {
  return Date.now();
}

/**
 * Calls `callback` once at least `ms` milliseconds on, while the call in progress waits for something or when it returns.
 * @param {(...args: unknown[]) => void} callback
 * @param {number} [ms]
 * @param {...unknown} args
 * @returns {number} the timer's id
 */
export function setTimeout(callback, ms = 0, ...args) {
  if (typeof callback !== 'function') throw new TypeError('setTimeout takes a function');
  counter += 1;
  pending.push({ id: counter, due: now() + Math.max(0, Number(ms) || 0), run: () => callback(...args), every: null });
  return counter;
}

/**
 * Calls `callback` every `ms` milliseconds while the call waits, until it returns.
 * @param {(...args: unknown[]) => void} callback
 * @param {number} [ms]
 * @param {...unknown} args
 * @returns {number}
 */
export function setInterval(callback, ms = 0, ...args) {
  if (typeof callback !== 'function') throw new TypeError('setInterval takes a function');
  counter += 1;
  const every = Math.max(1, Number(ms) || 0);
  pending.push({ id: counter, due: now() + every, run: () => callback(...args), every });
  return counter;
}

/** @param {number | undefined} id */
export function clearTimeout(id) {
  pending = pending.filter((timer) => timer.id !== id);
}

export const clearInterval = clearTimeout;

/** Runs the timers that are due, in the order of their times, and answers how many ran. */
export function runDue() {
  let ran = 0;
  for (;;) {
    const at = now();
    const due = pending.filter((timer) => timer.due <= at).sort((a, b) => a.due - b.due || a.id - b.id)[0];
    if (!due) return ran;
    if (due.every === null) pending = pending.filter((timer) => timer !== due);
    else due.due = at + due.every;
    ran += 1;
    due.run();
  }
}

/** Milliseconds until the next timer is due (`Infinity` with none). */
function untilNext() {
  let soonest = Infinity;
  for (const timer of pending) soonest = Math.min(soonest, timer.due - now());
  return soonest;
}

/** Drops every timer that has not run: the call is over. */
export function dropTimers() {
  pending = [];
}

/**
 * What a waiting call does between its looks: the timers that are due run, and the host's other calls, queued behind this one, answer.
 * @returns {number} how many calls answered
 */
export function tick() {
  runDue();
  return yieldCalls();
}

/** @type {Int32Array | null} */
let sleeper;
try {
  sleeper = typeof SharedArrayBuffer === 'function' && typeof Atomics === 'object' ? new Int32Array(new SharedArrayBuffer(4)) : null;
} catch {
  sleeper = null;
}

/**
 * Waits `ms` milliseconds inside the call, running due timers and letting the host's other calls through as it goes. Under Node the
 * thread sleeps; under QuickJS, which has nothing that blocks, it looks at the clock between those, which counts against the call's
 * operations: wait for a program or a reply (they block in the host) when the wait is long.
 * @param {number} ms
 */
export function sleep(ms) {
  const end = now() + Math.max(0, Number(ms) || 0);
  for (;;) {
    tick();
    const left = end - now();
    if (left <= 0) return;
    if (sleeper) {
      try {
        Atomics.wait(sleeper, 0, 0, Math.max(1, Math.min(left, 50, untilNext())));
      } catch {
        sleeper = null;
      }
    }
  }
}
