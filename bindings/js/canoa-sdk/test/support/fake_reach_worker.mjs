// The stand-in `host_reach` of the SDK's tests, which runs in a worker thread: the kind's slots over temporary folders (one per place),
// real child processes and real HTTP. The SDK's code is synchronous, so the test's thread blocks on `Atomics.wait` while this thread
// does the asynchronous work (fake_reach.mjs is the thread's side of it).
//
// It answers as the host does: plain data for the models, the environment's words at the front of a failure (`not_found: ...`),
// handles with the objects' own slots. It is not a mock of the SDK's code; the SDK reaches it only through the slots the kind lists.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { parentPort, workerData } from 'node:worker_threads';

const STDOUT = 1;
const STDERR = 2;
const { root, places, defaultPlace, signal: signalBuffer, port } = workerData;
const signal = new Int32Array(signalBuffer);
for (const name of Object.keys(places)) fs.mkdirSync(path.join(root, name), { recursive: true });

/** A failure the way the host words it: a class name the main thread rebuilds, and the words. */
class Failure extends Error {
  constructor(kind, message) {
    super(message);
    this.kind = kind;
  }
}

const NOT_FOUND = (m) => new Failure('NotFound', m);
const WORD = (word, m) => new Failure('BadValue', `${word}: ${m}`);

function failure(error) {
  if (error instanceof Failure) return error;
  const code = error?.code;
  const text = String(error?.message ?? error);
  if (code === 'ENOENT') return NOT_FOUND(`not_found: ${text}`);
  if (code === 'EACCES' || code === 'EPERM') return WORD('denied', text);
  if (code === 'EEXIST') return WORD('exists', text);
  if (code === 'ENOTDIR') return WORD('not_a_directory', text);
  if (code === 'EISDIR') return WORD('is_a_directory', text);
  if (code === 'ENOTEMPTY') return WORD('not_empty', text);
  return WORD('io', text);
}

const seconds = (ms) => ({ secs: Math.floor(ms / 1000), nanos: Math.floor((ms % 1000) * 1e6) });

function statOf(file, follow) {
  let s;
  try {
    s = follow ? fs.statSync(file) : fs.lstatSync(file);
  } catch (error) {
    throw failure(error);
  }
  const kind = s.isDirectory() ? 'dir' : s.isSymbolicLink() ? 'symlink' : s.isFile() ? 'file' : 'other';
  return { kind, size: s.size, modified: seconds(s.mtimeMs), accessed: seconds(s.atimeMs), mode: s.mode & 0o7777, links: s.nlink };
}

const log = { requests: [], calls: [] };
const handles = new Map();
let next = 1;
const keep = (kind, object) => {
  const id = next++;
  handles.set(id, { kind, object });
  return { __handle: id, kind };
};

function placeName(name) {
  const wanted = name || defaultPlace;
  if (!(wanted in places)) throw NOT_FOUND(`not_found: this host has no environment ${wanted}`);
  return wanted;
}

function real(place, given) {
  const parts = String(given)
    .replace(/^[A-Za-z]:/, '')
    .split(/[\\/]+/)
    .filter((p) => p && p !== '.');
  return path.join(root, placeName(place), ...parts);
}

class FakeFile {
  constructor(file, options) {
    this.file = file;
    try {
      if (options.create_new) fs.closeSync(fs.openSync(file, 'wx'));
      else if (options.create && !fs.existsSync(file)) fs.writeFileSync(file, '');
      if (options.truncate) fs.writeFileSync(file, '');
      this.fd = fs.openSync(file, options.write ? 'r+' : 'r');
    } catch (error) {
      throw failure(error);
    }
  }

  readAt(offset, length) {
    const buffer = Buffer.alloc(length);
    const count = fs.readSync(this.fd, buffer, 0, length, Number(offset));
    return { count, bytes: buffer.subarray(0, count) };
  }

  writeAt(offset, data) {
    return fs.writeSync(this.fd, data, 0, data.length, Number(offset));
  }

  setLen(length) {
    fs.ftruncateSync(this.fd, Number(length));
  }

  sync() {
    fs.fsyncSync(this.fd);
  }

  stat() {
    return statOf(this.file, true);
  }

  destroy() {
    try {
      fs.closeSync(this.fd);
    } catch {
      // closed already
    }
  }
}

class FakeProcess {
  constructor(argv, cwd, env, stdin) {
    this.child = spawn(argv[0], argv.slice(1), { cwd, env, stdio: [stdin ? 'pipe' : 'ignore', 'pipe', 'pipe'] });
    this.queues = { [STDOUT]: [], [STDERR]: [] };
    this.done = { [STDOUT]: false, [STDERR]: false };
    this.waiters = { items: [] };
    this.exit = null;
    this.failed = null;
    for (const [stream, pipe] of [[STDOUT, this.child.stdout], [STDERR, this.child.stderr]]) {
      pipe.on('data', (chunk) => {
        this.queues[stream].push(chunk);
        this.wake();
      });
      pipe.on('end', () => {
        this.done[stream] = true;
        this.wake();
      });
    }
    this.child.on('exit', (code, sig) => {
      this.exit = { code, signal: sig ? 9 : null };
      this.wake();
    });
    this.child.on('error', (error) => {
      this.failed = error;
      this.done[STDOUT] = this.done[STDERR] = true;
      this.exit = { code: 127 };
      this.wake();
    });
    this.child.stdin?.on('error', () => {});
  }

  wake() {
    const waiting = this.waiters.items;
    this.waiters.items = [];
    for (const wake of waiting) wake();
  }

  /** Resolves when something changes or `ms` pass. */
  changed(ms) {
    return new Promise((resolve) => {
      const timer = setTimeout(resolve, ms);
      this.waiters.items.push(() => {
        clearTimeout(timer);
        resolve();
      });
    });
  }

  async read(stream, length, waitMs) {
    if (!this.queues[stream].length && !this.done[stream] && waitMs) await this.changed(waitMs);
    if (this.queues[stream].length) {
      const chunk = this.queues[stream].shift();
      const take = chunk.subarray(0, length);
      if (chunk.length > take.length) this.queues[stream].unshift(chunk.subarray(take.length));
      return { count: take.length, bytes: take };
    }
    return { count: this.done[stream] ? -1 : 0, bytes: Buffer.alloc(0) };
  }

  write(data) {
    if (!this.child.stdin || this.child.stdin.destroyed) throw new Failure('Gone', 'the input is closed');
    this.child.stdin.write(Buffer.from(data));
    return data.length;
  }

  closeInput() {
    this.child.stdin?.end();
  }

  async wait(waitMs) {
    if (this.exit === null && waitMs) await this.changed(waitMs);
    return this.exit;
  }

  async kill() {
    this.child.kill('SIGKILL');
    if (this.exit === null) await this.changed(5000);
    return this.exit ?? { code: -1 };
  }

  pid() {
    return this.child.pid;
  }

  signal(name) {
    if (name === 'terminate' || name === 'kill') this.child.kill();
    return { delivered: true, ended: name === 'terminate' || name === 'kill' };
  }

  async destroy() {
    if (this.exit === null) await this.kill();
  }

  running() {
    return this.exit === null;
  }
}

class FakeExchange {
  constructor(request) {
    this.request = request;
    this.body = [];
    this.response = null;
    this.queue = [];
    this.ended = false;
    this.waiters = [];
  }

  write(data) {
    this.body.push(Buffer.from(data));
    return data.length;
  }

  async finish() {
    this.response = await send(this.request, Buffer.concat(this.body), (chunk) => {
      this.queue.push(chunk);
      this.wake();
    }, () => {
      this.ended = true;
      this.wake();
    });
    return this.response.head;
  }

  wake() {
    const waiting = this.waiters;
    this.waiters = [];
    for (const w of waiting) w();
  }

  async read(length, waitMs) {
    if (!this.queue.length && !this.ended && waitMs) {
      await new Promise((resolve) => {
        const timer = setTimeout(resolve, waitMs);
        this.waiters.push(() => {
          clearTimeout(timer);
          resolve();
        });
      });
    }
    if (this.queue.length) {
      const chunk = this.queue.shift();
      const take = chunk.subarray(0, length);
      if (chunk.length > take.length) this.queue.unshift(chunk.subarray(take.length));
      return { count: take.length, bytes: take };
    }
    return { count: this.ended ? -1 : 0, bytes: Buffer.alloc(0) };
  }

  cancel() {
    this.response?.raw.destroy();
    this.ended = true;
  }

  destroy() {
    this.cancel();
  }
}

/** Sends a request to a loopback server; `onData` and `onEnd` see the body as it comes. */
function send(request, body, onData, onEnd) {
  const headers = {};
  for (const h of request.headers ?? []) {
    if (!['transfer-encoding', 'content-length'].includes(h.name.toLowerCase())) headers[h.name] = h.value;
  }
  log.requests.push({ method: request.method, url: request.url, headers, body, request });
  const url = new URL(request.url);
  if (url.hostname !== '127.0.0.1' && url.hostname !== 'localhost') throw WORD('route', 'the fake reach reaches loopback only');
  return new Promise((resolve, reject) => {
    const out = http.request(
      { method: request.method, hostname: url.hostname, port: url.port, path: url.pathname + url.search, headers, agent: false },
      (response) => {
        const head = {
          status: response.statusCode,
          reason: response.statusMessage,
          headers: response.rawHeaders.reduce((all, value, i, raw) => (i % 2 ? all : [...all, { name: value, value: raw[i + 1] }]), []),
          url: request.url,
        };
        response.on('data', (chunk) => onData(chunk));
        response.on('end', onEnd);
        response.on('error', onEnd);
        resolve({ head, raw: response });
      },
    );
    out.on('error', (error) => reject(new Failure('BadValue', `connect: ${error.message}`)));
    out.end(body.length ? body : undefined);
  });
}

const reach = {
  scope() {
    log.calls.push('scope');
    return { kind: 'host', place: defaultPlace, route: "the host's network" };
  },
  places() {
    log.calls.push('places');
    return Object.entries(places).map(([name, paths]) => ({
      name,
      title: name,
      os: paths === 'windows' ? 'windows' : 'linux',
      arch: 'x86_64',
      paths,
      local: true,
      state: 'ready',
      exec: true,
      files: true,
      terminal: false,
      cwd: paths === 'windows' ? 'C:\\work' : '/work',
    }));
  },
  stat: (place, file, follow) => statOf(real(place, file), follow),
  list(place, file, after, max) {
    const folder = real(place, file);
    let names;
    try {
      names = fs.readdirSync(folder).sort();
    } catch (error) {
      throw failure(error);
    }
    names = names.filter((n) => !after || n > after);
    const page = names.slice(0, max || names.length);
    return {
      entries: page.map((name) => ({ name, stat: statOf(path.join(folder, name), false) })),
      next: page.length < names.length ? page[page.length - 1] : null,
    };
  },
  readFile(place, file, maxBytes) {
    const target = real(place, file);
    try {
      if (fs.statSync(target).size > Number(maxBytes)) throw WORD('invalid', 'the file is longer than the most this call may hold');
      return fs.readFileSync(target);
    } catch (error) {
      throw failure(error);
    }
  },
  writeFile(place, file, data, options) {
    const target = real(place, file);
    try {
      if (options.parents) fs.mkdirSync(path.dirname(target), { recursive: true });
      const temporary = `${target}.tmp`;
      fs.writeFileSync(temporary, data);
      fs.renameSync(temporary, target);
    } catch (error) {
      throw failure(error);
    }
  },
  openFile: (place, file, options) => keep('file', new FakeFile(real(place, file), options)),
  createDir(place, file, parents) {
    try {
      fs.mkdirSync(real(place, file), { recursive: parents });
    } catch (error) {
      throw failure(error);
    }
  },
  remove(place, file, recursive) {
    const target = real(place, file);
    try {
      const s = fs.lstatSync(target);
      if (s.isDirectory()) (recursive ? fs.rmSync(target, { recursive: true }) : fs.rmdirSync(target));
      else fs.unlinkSync(target);
    } catch (error) {
      throw failure(error);
    }
  },
  rename(place, from, to, overwrite) {
    const target = real(place, to);
    if (!overwrite && fs.existsSync(target)) throw WORD('exists', 'the target is there');
    try {
      fs.renameSync(real(place, from), target);
    } catch (error) {
      throw failure(error);
    }
  },
  readLink(place, file) {
    try {
      return fs.readlinkSync(real(place, file));
    } catch (error) {
      throw failure(error);
    }
  },
  symlink(place, target, link, toDirectory) {
    try {
      fs.symlinkSync(target, real(place, link), toDirectory ? 'dir' : 'file');
    } catch (error) {
      throw failure(error);
    }
  },
  setTimes(place, file, accessed, modified) {
    const target = real(place, file);
    const s = fs.statSync(target);
    const at = (t, old) => (t ? t.secs + t.nanos / 1e9 : old / 1000);
    fs.utimesSync(target, at(accessed, s.atimeMs), at(modified, s.mtimeMs));
  },
  setMode: (place, file, mode) => fs.chmodSync(real(place, file), mode),
  spawn(place, start) {
    log.calls.push('spawn');
    let argv;
    if (start.script != null) argv = [process.execPath, '-e', start.script];
    else argv = [...start.argv];
    const env = { ...process.env };
    for (const item of start.env ?? []) {
      if (item.value == null) delete env[item.name];
      else env[item.name] = item.value;
    }
    const cwd = start.cwd ? real(place, start.cwd) : undefined;
    const made = new FakeProcess(argv, cwd, env, Boolean(start.stdin));
    processes.push(made);
    return keep('process', made);
  },
  openTerminal(place) {
    throw new Failure('Unsupported', `unsupported: ${placeName(place)} has no terminal`);
  },
  fetch: async (request) => {
    log.calls.push('fetch');
    const chunks = [];
    const sent = await send(request, Buffer.from(request.body ?? []), (c) => chunks.push(c), () => {});
    await new Promise((resolve) => (sent.raw.complete ? resolve() : sent.raw.on('end', resolve)));
    const body = Buffer.concat(chunks);
    if (request.max_reply_bytes != null && body.length > request.max_reply_bytes) throw WORD('too_large', 'the reply is longer than the most this call may hold');
    return { head: sent.head, body };
  },
  begin(request) {
    log.calls.push('begin');
    return keep('exchange', new FakeExchange(request));
  },
};

const processes = [];

/** What a method of a handle does, by kind: its answer, with a buffer a reader fills as `{count, bytes}`. */
const handleMethods = {
  file: {
    readAt: (o, [offset, length]) => o.readAt(offset, length),
    writeAt: (o, [offset, data]) => o.writeAt(offset, data),
    setLen: (o, [length]) => o.setLen(length),
    sync: (o) => o.sync(),
    stat: (o) => o.stat(),
    destroy: (o) => o.destroy(),
  },
  process: {
    read: (o, [stream, length, wait]) => o.read(stream, length, Number(wait)),
    write: (o, [data]) => o.write(data),
    closeInput: (o) => o.closeInput(),
    wait: (o, [wait]) => o.wait(Number(wait)),
    kill: (o) => o.kill(),
    pid: (o) => o.pid(),
    signal: (o, [name]) => o.signal(name),
    destroy: (o) => o.destroy(),
  },
  exchange: {
    write: (o, [data]) => o.write(data),
    finish: (o) => o.finish(),
    read: (o, [length, wait]) => o.read(length, Number(wait)),
    cancel: (o) => o.cancel(),
    destroy: (o) => o.destroy(),
  },
};

const extra = {
  log: () => ({ requests: log.requests.map((r) => ({ ...r, body: Buffer.from(r.body) })), calls: log.calls }),
  running: () => processes.filter((p) => p.running()).length,
  endCall: async () => {
    for (const p of processes) if (p.running()) await p.kill();
  },
  handles: () => handles.size,
};

async function handle(message) {
  const { method, args, handle: id } = message;
  try {
    let value;
    if (id !== undefined) {
      const held = handles.get(id);
      if (!held) throw new Failure('Gone', 'the handle has been destroyed');
      value = await handleMethods[held.kind][method](held.object, args);
      if (method === 'destroy') handles.delete(id);
    } else if (method in extra) {
      value = await extra[method](...args);
    } else {
      value = await reach[method](...args);
    }
    return { ok: true, value };
  } catch (error) {
    const f = failure(error);
    return { ok: false, kind: f.kind, message: f.message };
  }
}

parentPort.on('message', async (message) => {
  const reply = await handle(message);
  port.postMessage(reply);
  Atomics.store(signal, 0, 1);
  Atomics.notify(signal, 0);
});
