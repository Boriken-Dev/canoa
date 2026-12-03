// Programs a place runs through the reach, in `hostctl`'s shape: `run` answers a `CompletedProcess`, `spawn` a `Process` that reads and
// writes while the program runs. The handles the reach gives out end with the call, and a program still running then is killed with
// its tree, so a process is used within the slot that started it.
import { NotImplementedError, OSError, ValueError, translate } from './errors.js';
import { call, destroy } from './reach.js';
import { now, tick } from './timers.js';

const STDOUT = 1;
const STDERR = 2;
const CHUNK = 64 * 1024;
const SLICE_MS = 50;

/** A program that ended with a status other than 0, under `check`. */
export class CalledProcessError extends Error {
  /**
   * @param {number} returncode
   * @param {string[] | string} cmd
   * @param {Uint8Array | string | null} stdout
   * @param {Uint8Array | string | null} stderr
   */
  constructor(returncode, cmd, stdout, stderr) {
    super(`Command ${JSON.stringify(cmd)} returned non-zero exit status ${returncode}.`);
    this.name = 'CalledProcessError';
    this.returncode = returncode;
    this.cmd = cmd;
    this.stdout = stdout;
    this.stderr = stderr;
  }
}

/** A program that did not end within its timeout; the host has killed it. */
export class TimeoutExpired extends Error {
  /**
   * @param {string[] | string} cmd
   * @param {number} timeout seconds
   * @param {Uint8Array | string | null} stdout
   * @param {Uint8Array | string | null} stderr
   */
  constructor(cmd, timeout, stdout, stderr) {
    super(`Command ${JSON.stringify(cmd)} timed out after ${timeout} seconds`);
    this.name = 'TimeoutExpired';
    this.cmd = cmd;
    this.timeout = timeout;
    this.stdout = stdout;
    this.stderr = stderr;
  }
}

/**
 * @typedef {object} RunOptions
 * @property {string | { toString(): string }} [cwd] the program's working folder, in the place's syntax
 * @property {Record<string, string | null | undefined>} [env] changes to the environment; `null` removes a variable
 * @property {string | Uint8Array} [input] what the program reads from its standard input
 * @property {number} [timeout] seconds; the program is killed past it and `TimeoutExpired` is raised
 * @property {boolean} [check] raise `CalledProcessError` for a status other than 0 (default `true`)
 * @property {boolean} [captureOutput] keep what the program writes (default `true`)
 * @property {string} [encoding] decode the output (and encode `input`) as text
 * @property {boolean} [text] the same as `encoding: 'utf-8'`
 * @property {string} [shell] the shell that runs a string command (default `sh`, or `cmd` where the place's paths are Windows')
 */

/**
 * @typedef {object} SpawnOptions
 * @property {string | { toString(): string }} [cwd]
 * @property {Record<string, string | null | undefined>} [env]
 * @property {boolean | { columns?: number, rows?: number }} [terminal] run on a terminal; needs a program (an array), not a script
 * @property {string} [encoding] read and write text
 * @property {string} [shell]
 * @property {string} [executable] the program started when no command is given
 */

/**
 * @typedef {object} ExecStart the reach's start of a program
 * @property {boolean} stdin
 * @property {string[]} [argv]
 * @property {string} [shell]
 * @property {string} [script]
 * @property {string} [cwd]
 * @property {{ name: string, value: string | null }[]} [env]
 */

/**
 * The reach's `ExecStart` for a command: an array is the program and its arguments, never through a shell; a string is a script the
 * place's shell runs.
 * @param {string | readonly unknown[]} command
 * @param {{ cwd?: unknown, env?: Record<string, string | null | undefined>, stdin: boolean, shell: string }} options
 * @returns {ExecStart}
 */
export function startOf(command, options) {
  /** @type {ExecStart} */
  const start = { stdin: options.stdin };
  if (typeof command === 'string') {
    start.shell = options.shell;
    start.script = command;
  } else {
    if (command.length === 0) throw new ValueError('a command is a program and its arguments, or a script');
    start.argv = command.map(String);
  }
  if (options.cwd !== undefined && options.cwd !== null) start.cwd = String(options.cwd);
  if (options.env) {
    start.env = Object.entries(options.env).map(([name, value]) => ({ name, value: value === undefined ? null : value }));
  }
  return start;
}

/**
 * The status a program's end stands for: its code, else minus the signal, else -1; `null` while it runs.
 * @param {any} exit
 * @returns {number | null}
 */
function exitCode(exit) {
  if (exit === null || exit === undefined) return null;
  if (exit.code !== undefined && exit.code !== null) return Number(exit.code);
  if (exit.signal !== undefined && exit.signal !== null) return -Number(exit.signal);
  return -1;
}

/** A started program or terminal, in the one shape `run` and `Process` use. */
class Started {
  /**
   * @param {any} handle
   * @param {boolean} terminal
   */
  constructor(handle, terminal) {
    this.handle = handle;
    this.terminal = terminal;
  }

  /**
   * @param {number} stream
   * @param {number} waitMs
   * @returns {Uint8Array | null} some bytes (empty when none came in time), or `null` once the stream has ended
   */
  read(stream, waitMs) {
    const buffer = new Uint8Array(CHUNK);
    try {
      const count = Number(this.terminal ? (stream === STDOUT ? this.handle.read(buffer, BigInt(waitMs)) : -1) : this.handle.read(stream, buffer, BigInt(waitMs)));
      return count < 0 ? null : buffer.slice(0, count);
    } catch (error) {
      throw translate(error);
    }
  }

  /** @param {Uint8Array} data */
  write(data) {
    let rest = data;
    try {
      while (rest.length > 0) {
        const taken = Number(this.handle.write(rest));
        rest = taken > 0 ? rest.slice(taken) : new Uint8Array(0);
      }
    } catch (error) {
      throw translate(error);
    }
  }

  closeInput() {
    if (this.terminal) throw new NotImplementedError('a terminal has no separate end of input');
    try {
      this.handle.closeInput();
    } catch (error) {
      throw translate(error);
    }
  }

  /**
   * @param {number} waitMs
   * @returns {number | null}
   */
  exit(waitMs) {
    try {
      return exitCode(call2(this.terminal ? this.handle.exit() : this.handle.wait(BigInt(waitMs))));
    } catch (error) {
      throw translate(error);
    }
  }

  /** @param {string} name */
  signal(name) {
    try {
      this.handle.signal(name);
    } catch (error) {
      throw translate(error);
    }
  }

  kill() {
    try {
      this.handle.kill();
    } catch {
      // Already gone: nothing is left to end.
    }
  }

  /**
   * @param {number} columns
   * @param {number} rows
   */
  resize(columns, rows) {
    if (!this.terminal) throw new NotImplementedError('process does not have a terminal');
    try {
      this.handle.resize(columns, rows);
    } catch (error) {
      throw translate(error);
    }
  }

  destroy() {
    destroy(this.handle);
  }
}

/** @param {any} value */
function call2(value) {
  // An answer of a handle's slot that the Node binding lends as a `Value`.
  if (value && typeof value === 'object' && typeof value.toJS === 'function') {
    try {
      return value.toJS();
    } finally {
      if (typeof value.close === 'function') value.close();
    }
  }
  return value;
}

/**
 * @param {string} place
 * @param {ExecStart} start
 * @param {boolean | { columns?: number, rows?: number } | undefined} terminal
 * @returns {Started}
 */
function launch(place, start, terminal) {
  if (!terminal) return new Started(call('spawn', place, start), false);
  if (start.script !== undefined) {
    throw new NotImplementedError('a terminal runs a program, not a script: pass the program and its arguments as an array');
  }
  const size = typeof terminal === 'object' ? terminal : {};
  /** @type {Record<string, unknown>} */
  const request = { cols: size.columns ?? 80, rows: size.rows ?? 24 };
  if (start.argv) request.program = { argv: start.argv };
  if (start.cwd !== undefined) request.cwd = start.cwd;
  if (start.env) request.env = start.env;
  return new Started(call('openTerminal', place, request), true);
}

/**
 * @param {Uint8Array[]} pieces
 * @returns {Uint8Array}
 */
function joined(pieces) {
  if (pieces.length === 1) return pieces[0];
  const out = new Uint8Array(pieces.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const piece of pieces) {
    out.set(piece, at);
    at += piece.length;
  }
  return out;
}

/** What a finished program left. */
export class CompletedProcess {
  /**
   * @param {string[] | string} args
   * @param {number} returncode
   * @param {Uint8Array | string | null} stdout
   * @param {Uint8Array | string | null} stderr
   */
  constructor(args, returncode, stdout, stderr) {
    this.args = args;
    this.returncode = returncode;
    this.stdout = stdout;
    this.stderr = stderr;
  }

  /** Raises `CalledProcessError` when the status is not 0. */
  checkReturncode() {
    if (this.returncode !== 0) throw new CalledProcessError(this.returncode, this.args, this.stdout, this.stderr);
  }
}

/**
 * @param {Uint8Array[]} pieces
 * @param {string | undefined} encoding
 * @returns {Uint8Array | string}
 */
function output(pieces, encoding) {
  const bytes = pieces.length === 0 ? new Uint8Array(0) : joined(pieces);
  return encoding ? new TextDecoder(encoding).decode(bytes) : bytes;
}

/**
 * Runs `command` in `place` to its end and answers what it left.
 * @param {string} place
 * @param {string | readonly unknown[]} command
 * @param {RunOptions} [options]
 * @param {string} [defaultShell]
 * @returns {CompletedProcess}
 */
export function run(place, command, options = {}, defaultShell = 'sh') {
  const { cwd, env, input, timeout, check = true, captureOutput = true, text = false, shell = defaultShell } = options;
  const encoding = options.encoding ?? (text ? 'utf-8' : undefined);
  const wantsInput = input !== undefined;
  const start = startOf(command, { cwd, env, stdin: wantsInput, shell });
  const label = typeof command === 'string' ? command : command.map(String);
  const started = launch(place, start, false);
  /** @type {Uint8Array[][]} */
  const pieces = [[], []];
  const ended = [false, false];
  const deadline = timeout === undefined ? null : now() + timeout * 1000;
  try {
    if (wantsInput) {
      if (input.length > 0) started.write(typeof input === 'string' ? new TextEncoder().encode(input) : input);
      started.closeInput();
    }
    for (;;) {
      let progressed = false;
      for (const index of [0, 1]) {
        if (ended[index]) continue;
        const chunk = started.read(index + 1, 0);
        if (chunk === null) ended[index] = true;
        else if (chunk.length > 0) {
          pieces[index].push(chunk);
          progressed = true;
        }
      }
      let code = null;
      if (ended[0] && ended[1]) {
        code = started.exit(SLICE_MS);
      } else if (!progressed) {
        const index = ended[0] ? 1 : 0;
        const chunk = started.read(index + 1, SLICE_MS);
        if (chunk === null) ended[index] = true;
        else if (chunk.length > 0) pieces[index].push(chunk);
      }
      if (code !== null) {
        const stdout = captureOutput ? output(pieces[0], encoding) : null;
        const stderr = captureOutput ? output(pieces[1], encoding) : null;
        const done = new CompletedProcess(label, code, stdout, stderr);
        if (check) done.checkReturncode();
        return done;
      }
      if (deadline !== null && now() >= deadline) {
        started.kill();
        throw new TimeoutExpired(label, timeout ?? 0, captureOutput ? output(pieces[0], encoding) : null, captureOutput ? output(pieces[1], encoding) : null);
      }
      tick();
    }
  } finally {
    started.kill();
    started.destroy();
  }
}

/**
 * How many bytes at the end of `bytes` start a UTF-8 sequence that is not complete.
 * @param {Uint8Array} bytes
 */
function incompleteTail(bytes) {
  for (let back = 1; back <= Math.min(3, bytes.length); back += 1) {
    const byte = bytes[bytes.length - back];
    if ((byte & 0xc0) === 0x80) continue;
    const need = byte >= 0xf0 ? 4 : byte >= 0xe0 ? 3 : byte >= 0xc0 ? 2 : 1;
    return need > back ? back : 0;
  }
  return 0;
}

/**
 * A program a place runs and the caller talks to: `read` and `readStderr` while it runs, `write`, `sendEof`, `wait`, `terminate`, `kill`,
 * `resize` (on a terminal) and `close`. Without an `encoding` the data is bytes.
 */
export class Process {
  #io;
  #command;
  #encoding;
  /** @type {[Uint8Array, Uint8Array]} */
  #pending = [new Uint8Array(0), new Uint8Array(0)];
  #ended;
  #closed = false;
  /** @type {number | null} */
  #returncode = null;

  /**
   * @param {Started} io
   * @param {string[] | string} command
   * @param {string} [encoding]
   * @internal
   */
  constructor(io, command, encoding) {
    this.#io = io;
    this.#command = command;
    this.#encoding = encoding;
    this.#ended = [false, io.terminal];
  }

  /** The program's status, or `null` while it runs. */
  get returncode() {
    if (this.#returncode === null && !this.#closed) this.#returncode = this.#io.exit(0);
    return this.#returncode;
  }

  /**
   * @param {number} index
   * @param {number} size
   * @returns {Uint8Array | string}
   */
  #read(index, size) {
    if (this.#io.terminal && index === 1) throw new NotImplementedError('a terminal combines standard output and error');
    const text = this.#encoding !== undefined;
    const emit = (/** @type {Uint8Array} */ bytes) => (text ? new TextDecoder(this.#encoding).decode(bytes) : bytes);
    if (size === 0) return emit(new Uint8Array(0));
    let buffer = this.#pending[index];
    this.#pending[index] = new Uint8Array(0);
    for (;;) {
      const finished = this.#ended[index] || this.#closed;
      if (size < 0) {
        if (finished) return emit(buffer);
      } else if (buffer.length > 0 || finished) {
        let n = Math.min(size, buffer.length);
        if (text) {
          // Never cut a character: take the rest of the one `size` ends in, and keep an unfinished one for the next read.
          while (n < buffer.length && (buffer[n] & 0xc0) === 0x80) n += 1;
          if (n === buffer.length && !finished) n -= incompleteTail(buffer);
        }
        if (n > 0 || finished) {
          this.#pending[index] = buffer.slice(n);
          return emit(buffer.subarray(0, n));
        }
      }
      const chunk = this.#io.read(index + 1, SLICE_MS);
      if (chunk === null) this.#ended[index] = true;
      else if (chunk.length > 0) buffer = buffer.length === 0 ? chunk : joined([buffer, chunk]);
      else tick();
    }
  }

  /**
   * Reads standard output: up to `size` bytes (or characters' bytes) once some are there, `''` or no bytes at the end; all of it, waiting
   * for the program to end, when no size is given.
   * @param {number} [size]
   */
  read(size = -1) {
    return this.#read(0, size);
  }

  /** @param {number} [size] */
  readStderr(size = -1) {
    return this.#read(1, size);
  }

  /** @param {string | Uint8Array} data */
  write(data) {
    if (this.#closed) throw new ValueError('process is closed');
    this.#io.write(typeof data === 'string' ? new TextEncoder().encode(data) : data);
  }

  /** Ends the program's standard input. */
  sendEof() {
    if (this.#closed) throw new ValueError('half-close of a closed process');
    this.#io.closeInput();
  }

  /**
   * @param {number} columns
   * @param {number} rows
   */
  resize(columns, rows) {
    if (!(columns > 0 && rows > 0)) throw new ValueError('terminal columns and rows must be positive');
    this.#io.resize(columns, rows);
  }

  /**
   * Waits for the program to end and answers its status; `TimeoutExpired` past `timeout` seconds (the program keeps running).
   * @param {number} [timeout]
   * @returns {number}
   */
  wait(timeout) {
    const deadline = timeout === undefined ? null : now() + timeout * 1000;
    for (;;) {
      const left = deadline === null ? null : Math.max(0, deadline - now());
      const slice = left === null ? SLICE_MS : Math.min(left, SLICE_MS);
      const code = this.#returncode ?? this.#io.exit(Math.floor(slice));
      if (code !== null) {
        this.#returncode = code;
        return code;
      }
      if (left !== null && left <= 0) throw new TimeoutExpired(this.#command, timeout ?? 0, null, null);
      tick();
    }
  }

  /** Asks the program to end. */
  terminate() {
    this.#io.signal('terminate');
  }

  /** Ends the program and everything it started. */
  kill() {
    this.#io.kill();
  }

  /** Ends the program if it still runs and lets go of the handle. */
  close() {
    if (this.#closed) return;
    if (this.#returncode === null) {
      try {
        this.#returncode = this.#io.exit(0);
      } catch (error) {
        if (!(error instanceof OSError)) throw error;
      }
      if (this.#returncode === null) this.#io.kill();
    }
    this.#closed = true;
    this.#io.destroy();
  }

  [Symbol.dispose ?? Symbol.for('Symbol.dispose')]() {
    this.close();
  }
}

/**
 * Starts a program in `place` that stays: the caller reads and writes it.
 * @param {string} place
 * @param {string | readonly unknown[] | undefined} command
 * @param {SpawnOptions} [options]
 * @param {string} [defaultShell]
 * @returns {Process}
 */
export function spawn(place, command, options = {}, defaultShell = 'sh') {
  const { cwd, env, terminal, encoding, shell = defaultShell, executable } = options;
  if (command === undefined || (Array.isArray(command) && command.length === 0)) {
    command = [executable ?? defaultShell];
  }
  const start = startOf(command, { cwd, env, stdin: true, shell });
  const started = launch(place, start, terminal);
  return new Process(started, typeof command === 'string' ? command : command.map(String), encoding);
}
