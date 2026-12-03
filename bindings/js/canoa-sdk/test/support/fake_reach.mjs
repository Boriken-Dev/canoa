// The test thread's side of the stand-in `host_reach` (fake_reach_worker.mjs): the kind's slots as synchronous methods, each a message
// to the worker thread that does the work while this thread waits on `Atomics.wait`. A handle the reach gives out is a proxy whose
// methods are messages too. Failures arrive as the classes Guatiao's binding raises (`NotFound`, `BadValue`, `Gone`, `Unsupported`).
import { MessageChannel, Worker, receiveMessageOnPort } from 'node:worker_threads';
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';

import { BadValue, Busy, Gone, NotFound, Unsupported } from 'guatiao';

const KINDS = { NotFound, BadValue, Gone, Unsupported, Busy };

export class FakeReach {
  /**
   * @param {{ places?: Record<string, 'posix' | 'windows'>, default?: string }} [options] each place is a folder under a temporary root
   */
  constructor({ places = { here: 'posix' }, default: defaultPlace = 'here' } = {}) {
    this.root = mkdtempSync(path.join(tmpdir(), 'canoa-fake-reach-'));
    for (const name of Object.keys(places)) mkdirSync(path.join(this.root, name), { recursive: true });
    this.signal = new Int32Array(new SharedArrayBuffer(4));
    const { port1, port2 } = new MessageChannel();
    this.port = port1;
    this.worker = new Worker(new URL('./fake_reach_worker.mjs', import.meta.url), {
      workerData: { root: this.root, places, defaultPlace, signal: this.signal.buffer, port: port2 },
      transferList: [port2],
    });
    this.worker.unref();
    this.closed = false;
    for (const name of [
      'scope', 'places', 'stat', 'list', 'readFile', 'writeFile', 'openFile', 'createDir', 'remove', 'rename', 'readLink', 'symlink',
      'setTimes', 'setMode', 'spawn', 'openTerminal', 'fetch', 'begin',
    ]) {
      /** @type {any} */ (this)[name] = (/** @type {unknown[]} */ ...args) => this.#call(name, args);
    }
    this.services = () => [];
    this.service = () => {
      throw new NotFound('not_found: no service');
    };
    this.config = () => {
      throw new NotFound('not_found: no configuration');
    };
  }

  /** @param {{ method: string, args: unknown[], handle?: number }} message */
  #rpc(message) {
    Atomics.store(this.signal, 0, 0);
    this.worker.postMessage(message);
    const waited = Atomics.wait(this.signal, 0, 0, 60_000);
    if (waited === 'timed-out') throw new Error(`the fake reach did not answer ${message.method}`);
    const received = receiveMessageOnPort(this.port);
    if (!received) throw new Error('the fake reach left no answer');
    const reply = received.message;
    if (!reply.ok) throw new (KINDS[/** @type {keyof typeof KINDS} */ (reply.kind)] ?? BadValue)(reply.message);
    return reply.value;
  }

  /**
   * @param {string} method
   * @param {unknown[]} args
   */
  #call(method, args) {
    const value = this.#rpc({ method, args });
    return value && value.__handle ? this.#proxy(value.__handle) : value;
  }

  /** @param {number} id */
  #proxy(id) {
    const rpc = (/** @type {string} */ method, /** @type {unknown[]} */ args) => this.#rpc({ method, args, handle: id });
    /** @type {Record<string, (...args: any[]) => any>} */
    const methods = {
      readAt: (offset, dst) => fill(dst, rpc('readAt', [offset, dst.length])),
      writeAt: (offset, data) => rpc('writeAt', [offset, data]),
      setLen: (length) => rpc('setLen', [length]),
      sync: () => rpc('sync', []),
      stat: () => rpc('stat', []),
      destroy: () => rpc('destroy', []),
      write: (data) => rpc('write', [data]),
      closeInput: () => rpc('closeInput', []),
      wait: (ms) => rpc('wait', [ms]),
      kill: () => rpc('kill', []),
      pid: () => rpc('pid', []),
      signal: (name) => rpc('signal', [name]),
      finish: () => rpc('finish', []),
      cancel: () => rpc('cancel', []),
      // A process reads (stream, dst, wait); an exchange reads (dst, wait).
      read: (...args) => {
        if (args.length === 3) return fill(args[1], rpc('read', [args[0], args[1].length, args[2]]));
        return fill(args[0], rpc('read', [args[0].length, args[1]]));
      },
    };
    return methods;
  }

  /** What the reach was asked: `{ requests, calls }`. */
  log() {
    return this.#rpc({ method: 'log', args: [] });
  }

  /** How many programs still run. */
  running() {
    return this.#rpc({ method: 'running', args: [] });
  }

  /** How many handles are open. */
  handles() {
    return this.#rpc({ method: 'handles', args: [] });
  }

  /** What the host does when a call returns: a program still running is killed. */
  endCall() {
    this.#rpc({ method: 'endCall', args: [] });
  }

  close() {
    if (this.closed) return;
    this.closed = true;
    try {
      this.endCall();
    } finally {
      void this.worker.terminate();
      rmSync(this.root, { recursive: true, force: true });
    }
  }
}

/**
 * @param {Uint8Array} dst
 * @param {{ count: number, bytes: Uint8Array }} answer
 */
function fill(dst, answer) {
  dst.set(answer.bytes.subarray(0, Math.max(0, answer.count)));
  return answer.count;
}
