// A path in a place the host reaches, in `pathapi`'s shape and in camel case: names, parent and suffixes (pure, in the place's syntax:
// POSIX or Windows), and what a path does in its place (stat, list, read, write, open, make, remove, rename, link), by the reach's
// file calls. Every operation looks the reach up when it runs, so a path made in one slot call raises "no host call in progress" when
// used in none; an opened file holds its handle and ends with the call.
import {
  FileExistsError,
  FileNotFoundError,
  IsADirectoryError,
  NotADirectoryError,
  OSError,
  ValueError,
  isGone,
  translate,
} from './errors.js';
import { call, destroy, findPlace, plain } from './reach.js';
import { tick } from './timers.js';

const LISTING_PAGE = 1024;
const READ_WHOLE = 1n << 40n;
const CHUNK = 64 * 1024;

/**
 * @typedef {object} Flavour
 * @property {'posix' | 'windows'} paths
 * @property {string} sep
 * @property {boolean} insensitive whether names that differ in case are one
 */

/** @type {Flavour} */
const POSIX = { paths: 'posix', sep: '/', insensitive: false };
/** @type {Flavour} */
const WINDOWS = { paths: 'windows', sep: '\\', insensitive: true };

/**
 * @typedef {object} Parsed
 * @property {string} drive `C:` or `\\server\share`, or `''`
 * @property {string} root `/`, `\`, or `''`
 * @property {string[]} names
 */

/**
 * @param {Flavour} flavour
 * @param {string} text one segment
 * @returns {Parsed}
 */
function parseSegment(flavour, text) {
  if (flavour.paths === 'posix') {
    const rooted = text.startsWith('/');
    return { drive: '', root: rooted ? '/' : '', names: text.split('/').filter((n) => n !== '' && n !== '.') };
  }
  let rest = text.replace(/\//g, '\\');
  let drive = '';
  const letter = /^[A-Za-z]:/.exec(rest);
  const unc = /^\\\\([^\\]+)\\([^\\]+)/.exec(rest);
  if (unc) {
    drive = unc[0];
    rest = rest.slice(unc[0].length);
  } else if (letter) {
    drive = letter[0];
    rest = rest.slice(2);
  }
  const root = rest.startsWith('\\') ? '\\' : '';
  return { drive, root, names: rest.split('\\').filter((n) => n !== '' && n !== '.') };
}

/**
 * @param {Flavour} flavour
 * @param {string} a
 * @param {string} b
 */
function same(flavour, a, b) {
  return flavour.insensitive ? a.toLowerCase() === b.toLowerCase() : a === b;
}

/**
 * The drive, root and names of `segments` joined as `pathlib` joins them: a later segment that is rooted starts again, and one with
 * a different drive starts again with that drive.
 * @param {Flavour} flavour
 * @param {string[]} segments
 * @returns {Parsed}
 */
function join(flavour, segments) {
  /** @type {Parsed} */
  let at = { drive: '', root: '', names: [] };
  for (const segment of segments) {
    const next = parseSegment(flavour, segment);
    if (next.drive !== '' && !same(flavour, next.drive, at.drive)) at = next;
    else if (next.root !== '') at = { drive: next.drive || at.drive, root: next.root, names: next.names };
    else at = { ...at, names: [...at.names, ...next.names] };
  }
  return at;
}

/** The `FileStat` of the reach's answer: what is there, its size, times and mode. */
export class FileStat {
  /**
   * @param {any} data the reach's `FileStat`
   */
  constructor(data) {
    /** @type {'file' | 'dir' | 'symlink' | 'other'} */
    this.kind = data.kind ?? 'file';
    /** @type {number} */
    this.size = Number(data.size ?? 0);
    /** @type {number | null} the permission bits, when the place has them */
    this.mode = data.mode == null ? null : Number(data.mode) & 0o7777;
    const seconds = (/** @type {any} */ time) => (time ? Number(time.secs ?? 0) * 1000 + Number(time.nanos ?? 0) / 1e6 : 0);
    /** @type {number} */
    this.mtimeMs = seconds(data.modified);
    /** @type {number} */
    this.atimeMs = seconds(data.accessed) || this.mtimeMs;
    /** @type {number} */
    this.ctimeMs = seconds(data.created) || this.mtimeMs;
    /** @type {number} */
    this.nlink = Number(data.links ?? 1) || 1;
    /** @type {number} */
    this.uid = Number(data.owner ?? 0) || 0;
  }

  get mtime() {
    return new Date(this.mtimeMs);
  }

  get atime() {
    return new Date(this.atimeMs);
  }

  get ctime() {
    return new Date(this.ctimeMs);
  }

  isDir() {
    return this.kind === 'dir';
  }

  isFile() {
    return this.kind === 'file';
  }

  isSymlink() {
    return this.kind === 'symlink';
  }
}

/** @param {number | undefined} milliseconds */
function timeModel(milliseconds) {
  if (milliseconds === undefined || milliseconds === null) return null;
  const secs = Math.floor(milliseconds / 1000);
  return { secs, nanos: Math.round((milliseconds - secs * 1000) * 1e6) % 1_000_000_000 };
}

/**
 * @param {string} mode a binary or text `open` mode
 * @returns {{ model: Record<string, boolean>, readable: boolean, writable: boolean, append: boolean, binary: boolean }}
 */
function openModel(mode) {
  const binary = mode.includes('b');
  const flags = mode.replace(/[bt]/g, '');
  if (!/^[rwax]\+?$/.test(flags) || (mode.includes('b') && mode.includes('t'))) throw new ValueError(`invalid mode: '${mode}'`);
  const plus = flags.includes('+');
  const base = flags[0];
  const model = {
    read: base === 'r' || plus,
    write: base !== 'r' || plus,
    create: base === 'w' || base === 'a',
    create_new: base === 'x',
    truncate: base === 'w',
    append: base === 'a',
  };
  return { model, readable: model.read, writable: model.write, append: base === 'a', binary };
}

/** @param {any} data bytes the reach answered */
function bytesOf(data) {
  return data instanceof Uint8Array ? data : new Uint8Array(data);
}

const closedFile = () => new ValueError('I/O operation on closed file');

/** A file the reach opened, read and written at positions; close it (or use `using`) before the slot returns. */
export class FileHandle {
  #handle;
  #readable;
  #writable;
  #append;
  #binary;
  #position = 0;

  /**
   * @param {any} handle the reach's `host_file`
   * @param {{ readable: boolean, writable: boolean, append: boolean, binary: boolean }} mode
   */
  constructor(handle, mode) {
    this.#handle = handle;
    this.#readable = mode.readable;
    this.#writable = mode.writable;
    this.#append = mode.append;
    this.#binary = mode.binary;
  }

  get closed() {
    return this.#handle === null;
  }

  /** The offset the next read or write happens at. */
  tell() {
    return this.#position;
  }

  /**
   * @template T
   * @param {(handle: any) => T} body
   * @returns {T}
   */
  #use(body) {
    if (this.#handle === null) throw closedFile();
    try {
      return body(this.#handle);
    } catch (error) {
      if (isGone(error)) throw closedFile();
      throw translate(error);
    }
  }

  #size() {
    return this.#use((h) => Number(plain(h.stat()).size ?? 0));
  }

  /**
   * Reads up to `size` bytes (all that is left without it). A text file answers a string, a binary one bytes; at the end, nothing.
   * @param {number} [size]
   * @returns {Uint8Array | string}
   */
  read(size) {
    if (!this.#readable) throw new OSError('not readable', 'EBADF', 9);
    /** @type {Uint8Array[]} */
    const pieces = [];
    let total = 0;
    const want = size === undefined || size < 0 ? Infinity : size;
    while (total < want) {
      const buffer = new Uint8Array(Math.min(CHUNK, want - total));
      const count = Number(this.#use((h) => h.readAt(BigInt(this.#position), buffer)));
      if (count <= 0) break;
      pieces.push(buffer.subarray(0, count));
      total += count;
      this.#position += count;
    }
    const bytes = concat(pieces, total);
    return this.#binary ? bytes : new TextDecoder().decode(bytes);
  }

  /**
   * Writes `data` (bytes, or a string for a text file) at the position, or at the end of a file opened to append; answers the count of bytes.
   * @param {Uint8Array | string} data
   */
  write(data) {
    if (!this.#writable) throw new OSError('not writable', 'EBADF', 9);
    const bytes = typeof data === 'string' ? new TextEncoder().encode(data) : data;
    let done = 0;
    while (done < bytes.length) {
      const at = this.#append ? this.#size() : this.#position;
      const taken = Number(this.#use((h) => h.writeAt(BigInt(at), bytes.slice(done))));
      if (taken <= 0) throw new OSError('the file took no more', 'ENOSPC', 28);
      done += taken;
      this.#position = at + taken;
    }
    return bytes.length;
  }

  /**
   * @param {number} offset
   * @param {number} [whence] 0 from the start, 1 from here, 2 from the end
   */
  seek(offset, whence = 0) {
    const base = whence === 0 ? 0 : whence === 1 ? this.#position : whence === 2 ? this.#size() : NaN;
    if (Number.isNaN(base)) throw new ValueError(`invalid whence (${whence}, should be 0, 1 or 2)`);
    if (base + offset < 0) throw new OSError('negative seek position', 'EINVAL', 22);
    this.#position = base + offset;
    return this.#position;
  }

  /** @param {number} [size] the length to cut or extend the file to; the position without it */
  truncate(size) {
    if (!this.#writable) throw new OSError('not writable', 'EBADF', 9);
    const length = size ?? this.#position;
    this.#use((h) => h.setLen(BigInt(length)));
    return length;
  }

  close() {
    const handle = this.#handle;
    this.#handle = null;
    destroy(handle);
  }

  [Symbol.dispose ?? Symbol.for('Symbol.dispose')]() {
    this.close();
  }
}

/**
 * @param {Uint8Array[]} pieces
 * @param {number} total
 */
function concat(pieces, total) {
  if (pieces.length === 1) return pieces[0].slice();
  const out = new Uint8Array(total);
  let at = 0;
  for (const piece of pieces) {
    out.set(piece, at);
    at += piece.length;
  }
  return out;
}

/**
 * @param {string} name
 * @param {boolean} windows
 */
function safeChildName(name, windows) {
  return name !== '' && name !== '.' && name !== '..' && !name.includes('/') && !name.includes('\0') && !(windows && /[\\:]/.test(name));
}

/**
 * The expression a glob segment stands for: `*`, `?`, `[abc]`, `[!abc]`.
 * @param {string} pattern
 * @param {boolean} insensitive
 */
function globExpression(pattern, insensitive) {
  let out = '';
  for (let i = 0; i < pattern.length; i += 1) {
    const c = pattern[i];
    if (c === '*') out += '[^/\\\\]*';
    else if (c === '?') out += '[^/\\\\]';
    else if (c === '[') {
      const end = pattern.indexOf(']', i + 2);
      if (end < 0) out += '\\[';
      else {
        const body = pattern.slice(i + 1, end);
        out += `[${body.startsWith('!') ? `^${body.slice(1)}` : body}]`;
        i = end;
      }
    } else out += c.replace(/[.+^${}()|\\/]/g, '\\$&');
  }
  return new RegExp(`^${out}$`, insensitive ? 'i' : '');
}

/** A path in a place: `host.path(...)` makes one. It is immutable; every method that changes a part answers a new one. */
export class Path {
  /** @type {Flavour} */
  #flavour;
  /** @type {string} */
  #place;
  /** @type {Parsed} */
  #parsed;

  /**
   * @param {string} place the place's name: `here`, an environment's, or `''` for the scope's default
   * @param {'posix' | 'windows'} paths the syntax of the place's paths
   * @param {...(string | Path)} segments
   */
  constructor(place, paths, ...segments) {
    this.#place = place;
    this.#flavour = paths === 'windows' ? WINDOWS : POSIX;
    this.#parsed = join(
      this.#flavour,
      segments.map((s) => (s instanceof Path ? s.toString() : String(s))),
    );
  }

  /** The place this path is in: `here`, an environment's name, or `''` for the scope's default. */
  get place() {
    return this.#place;
  }

  /** `posix` or `windows`: the syntax of the paths of this place. */
  get paths() {
    return this.#flavour.paths;
  }

  /**
   * @param {...(string | Path)} segments
   * @returns {Path}
   */
  #make(...segments) {
    return new Path(this.#place, this.#flavour.paths, ...segments);
  }

  /** @param {Parsed} parsed */
  #from(parsed) {
    const made = new Path(this.#place, this.#flavour.paths);
    made.#parsed = parsed;
    return made;
  }

  // The names

  get drive() {
    return this.#parsed.drive;
  }

  get root() {
    return this.#parsed.root;
  }

  get anchor() {
    return this.#parsed.drive + this.#parsed.root;
  }

  /** The parts: the anchor (when there is one), then each name. */
  get parts() {
    const anchor = this.anchor;
    return anchor ? [anchor, ...this.#parsed.names] : [...this.#parsed.names];
  }

  get name() {
    return this.#parsed.names[this.#parsed.names.length - 1] ?? '';
  }

  get suffix() {
    const name = this.name;
    const dot = name.lastIndexOf('.');
    return dot > 0 && dot < name.length - 1 ? name.slice(dot) : '';
  }

  get suffixes() {
    const name = this.name;
    if (name.endsWith('.')) return [];
    const bare = name.replace(/^\.+/, '');
    return bare
      .split('.')
      .slice(1)
      .map((s) => `.${s}`);
  }

  get stem() {
    const name = this.name;
    const suffix = this.suffix;
    return suffix ? name.slice(0, -suffix.length) : name;
  }

  /** @returns {Path} */
  get parent() {
    const { names } = this.#parsed;
    return names.length === 0 ? this : this.#from({ ...this.#parsed, names: names.slice(0, -1) });
  }

  get parents() {
    /** @type {Path[]} */
    const found = [];
    let at = /** @type {Path} */ (this);
    while (at.#parsed.names.length > 0) {
      at = at.parent;
      found.push(at);
    }
    return found;
  }

  isAbsolute() {
    const { drive, root } = this.#parsed;
    return this.#flavour.paths === 'posix' ? root !== '' : root !== '' && drive !== '';
  }

  /** @param {...(string | Path)} segments */
  joinpath(...segments) {
    return this.#make(this, ...segments);
  }

  /** @param {string} name */
  withName(name) {
    if (this.name === '') throw new ValueError(`${this} has an empty name`);
    const separators = this.#flavour.paths === 'windows' ? /[/\\]/ : /\//;
    if (name === '' || name === '.' || separators.test(name)) throw new ValueError(`invalid name '${name}'`);
    return this.#from({ ...this.#parsed, names: [...this.#parsed.names.slice(0, -1), name] });
  }

  /** @param {string} stem */
  withStem(stem) {
    return this.withName(stem + this.suffix);
  }

  /** @param {string} suffix `''` removes the suffix; any other starts with a dot */
  withSuffix(suffix) {
    if (suffix !== '' && (!suffix.startsWith('.') || suffix === '.' || /[/\\]/.test(suffix))) throw new ValueError(`invalid suffix '${suffix}'`);
    if (this.name === '') throw new ValueError(`${this} has an empty name`);
    return this.withName(this.stem + suffix);
  }

  /** @param {string | Path} other */
  #other(other) {
    return other instanceof Path ? other : this.#make(other);
  }

  /**
   * This path as seen from `other`, which must be a leading part of it.
   * @param {string | Path} other
   */
  relativeTo(other) {
    const base = this.#other(other);
    const flavour = this.#flavour;
    const prefix =
      same(flavour, base.#parsed.drive, this.#parsed.drive) &&
      base.#parsed.root === this.#parsed.root &&
      base.#parsed.names.length <= this.#parsed.names.length &&
      base.#parsed.names.every((n, i) => same(flavour, n, this.#parsed.names[i]));
    if (!prefix) throw new ValueError(`${this} is not in the subpath of ${base}`);
    return this.#from({ drive: '', root: '', names: this.#parsed.names.slice(base.#parsed.names.length) });
  }

  /** @param {string | Path} other */
  isRelativeTo(other) {
    try {
      this.relativeTo(other);
      return true;
    } catch (error) {
      if (error instanceof ValueError) return false;
      throw error;
    }
  }

  /** @param {unknown} other whether it is the same path, in the same place */
  equals(other) {
    return (
      other instanceof Path &&
      other.#place === this.#place &&
      other.#flavour === this.#flavour &&
      same(this.#flavour, other.toString(), this.toString())
    );
  }

  toString() {
    const { drive, root, names } = this.#parsed;
    const body = names.join(this.#flavour.sep);
    return drive + root + body || '.';
  }

  toJSON() {
    return this.toString();
  }

  // Where a relative path is: in the place's folder

  /** The path as an absolute one: a relative path is taken from the place's working folder (else its home, else its root). */
  absolute() {
    if (this.isAbsolute()) return this;
    const info = findPlace(this.#place);
    const base = info?.cwd || info?.home || (this.#flavour.paths === 'windows' ? '\\' : '/');
    return this.#make(base, this);
  }

  /** The absolute path with `.` and `..` taken out by their names (links are not followed). */
  resolve() {
    const full = this.absolute();
    /** @type {string[]} */
    const names = [];
    for (const name of full.#parsed.names) {
      if (name === '..') names.pop();
      else names.push(name);
    }
    return full.#from({ ...full.#parsed, names });
  }

  /** @returns {string} the text the host is asked about */
  #wire() {
    return this.absolute().toString();
  }

  // What is there

  /** @param {{ followSymlinks?: boolean }} [options] */
  stat({ followSymlinks = true } = {}) {
    return new FileStat(call('stat', this.#place, this.#wire(), followSymlinks));
  }

  lstat() {
    return this.stat({ followSymlinks: false });
  }

  /** @param {...unknown} _ignored */
  exists(..._ignored) {
    try {
      this.stat();
      return true;
    } catch (error) {
      if (error instanceof FileNotFoundError || error instanceof NotADirectoryError) return false;
      throw error;
    }
  }

  isFile() {
    return this.#kindIs('file');
  }

  isDir() {
    return this.#kindIs('dir');
  }

  isSymlink() {
    return this.#kindIs('symlink', false);
  }

  /**
   * @param {string} kind
   * @param {boolean} [follow]
   */
  #kindIs(kind, follow = true) {
    try {
      return this.stat({ followSymlinks: follow }).kind === kind;
    } catch (error) {
      if (error instanceof FileNotFoundError || error instanceof NotADirectoryError) return false;
      throw error;
    }
  }

  /**
   * The entries of this folder, page by page.
   * @returns {{ name: string, stat: FileStat | null }[]}
   */
  #scan() {
    const windows = this.#flavour.paths === 'windows';
    const found = [];
    let after = '';
    for (;;) {
      const page = call('list', this.#place, this.#wire(), after, LISTING_PAGE);
      for (const entry of page.entries ?? []) {
        if (entry.unnamed || !safeChildName(entry.name, windows)) continue;
        found.push({ name: String(entry.name), stat: entry.stat ? new FileStat(entry.stat) : null });
      }
      after = page.next ?? '';
      if (!after) return found;
    }
  }

  /** The entries of this folder, as paths, in the order the host lists them. */
  iterdir() {
    return this.#scan().map((entry) => this.joinpath(entry.name));
  }

  /**
   * The paths under this folder that `pattern` names: `*`, `?`, `[abc]` within a name, and `**` for any number of folders (`**` alone is
   * the folder's folders at any depth). Sorted by their text.
   * @param {string} pattern
   * @returns {Path[]}
   */
  glob(pattern) {
    const segments = pattern.split(/[/\\]/).filter((s) => s !== '' && s !== '.');
    if (segments.length === 0) throw new ValueError(`unacceptable pattern: '${pattern}'`);
    const insensitive = this.#flavour.insensitive;
    /** @type {Map<string, Path>} */
    const found = new Map();
    /**
     * @param {Path} folder
     * @param {number} at
     */
    const walk = (folder, at) => {
      const segment = segments[at];
      const last = at === segments.length - 1;
      if (segment === '**') {
        if (last) {
          for (const entry of folder.#scan()) if (entry.stat?.isDir() ?? folder.joinpath(entry.name).isDir()) walkDeep(folder.joinpath(entry.name));
          return;
        }
        walk(folder, at + 1);
        for (const entry of folder.#scan()) {
          if (entry.stat ? entry.stat.isDir() : folder.joinpath(entry.name).isDir()) walk(folder.joinpath(entry.name), at);
        }
        return;
      }
      const expression = globExpression(segment, insensitive);
      for (const entry of folder.#scan()) {
        if (!expression.test(entry.name)) continue;
        const child = folder.joinpath(entry.name);
        if (last) found.set(child.toString(), child);
        else if (entry.stat ? entry.stat.isDir() : child.isDir()) walk(child, at + 1);
      }
    };
    /** @param {Path} folder */
    const walkDeep = (folder) => {
      found.set(folder.toString(), folder);
      for (const entry of folder.#scan()) if (entry.stat ? entry.stat.isDir() : folder.joinpath(entry.name).isDir()) walkDeep(folder.joinpath(entry.name));
    };
    walk(this, 0);
    return [...found.values()].sort((a, b) => (a.toString() < b.toString() ? -1 : a.toString() > b.toString() ? 1 : 0));
  }

  /**
   * Every folder under this one, top down: `[folder, folderNames, fileNames]` (links to folders are listed as files and not entered).
   * @returns {[Path, string[], string[]][]}
   */
  walk() {
    /** @type {[Path, string[], string[]][]} */
    const found = [];
    /** @param {Path} folder */
    const visit = (folder) => {
      /** @type {string[]} */
      const folders = [];
      /** @type {string[]} */
      const files = [];
      for (const entry of folder.#scan()) {
        const stat = entry.stat ?? folder.joinpath(entry.name).lstat();
        (stat.isDir() ? folders : files).push(entry.name);
      }
      found.push([folder, folders, files]);
      for (const name of folders) visit(folder.joinpath(name));
    };
    visit(this);
    return found;
  }

  // Reading and writing

  /** The whole file as bytes. */
  readBytes() {
    try {
      return bytesOf(call('readFile', this.#place, this.#wire(), READ_WHOLE)).slice();
    } catch (error) {
      // Longer than the host holds in memory at once: read it a piece at a time.
      if (!(error instanceof OSError) || error.code !== 'EINVAL') throw error;
      const file = this.open('rb');
      try {
        return /** @type {Uint8Array} */ (file.read());
      } finally {
        file.close();
      }
    }
  }

  /** @param {string} [encoding] */
  readText(encoding = 'utf-8') {
    return new TextDecoder(encoding).decode(this.readBytes());
  }

  /**
   * Writes the whole file, all at once or not at all; the folder above must exist. Answers the count of bytes.
   * @param {Uint8Array | ArrayBuffer} data
   */
  writeBytes(data) {
    const bytes = data instanceof Uint8Array ? data : new Uint8Array(data);
    call('writeFile', this.#place, this.#wire(), bytes, { atomic: true, parents: false });
    return bytes.length;
  }

  /** @param {string} text */
  writeText(text) {
    return this.writeBytes(new TextEncoder().encode(text));
  }

  /**
   * Opens the file as Python's `open` does (`r`, `w`, `a`, `x`, `+`, `b`).
   * @param {string} [mode]
   */
  open(mode = 'r') {
    const parsed = openModel(mode);
    const handle = call('openFile', this.#place, this.#wire(), parsed.model);
    return new FileHandle(handle, parsed);
  }

  // Making and removing

  /** @param {{ parents?: boolean, existOk?: boolean, mode?: number }} [options] */
  mkdir({ parents = false, existOk = false, mode = 0o777 } = {}) {
    try {
      call('createDir', this.#place, this.#wire(), parents, mode);
    } catch (error) {
      if (existOk && error instanceof FileExistsError && this.isDir()) return;
      throw error;
    }
  }

  /** Removes a file or a link. @param {{ missingOk?: boolean }} [options] */
  unlink({ missingOk = false } = {}) {
    try {
      if (this.lstat().isDir()) throw new IsADirectoryError(`${this} is a directory`);
      call('remove', this.#place, this.#wire(), false);
    } catch (error) {
      if (!(missingOk && error instanceof FileNotFoundError)) throw error;
    }
  }

  /** Removes an empty folder. */
  rmdir() {
    if (!this.lstat().isDir()) throw new NotADirectoryError(`${this} is not a directory`);
    call('remove', this.#place, this.#wire(), false);
  }

  /**
   * Removes a file, a link or a folder; a folder that is not empty only with `recursive`.
   * @param {{ recursive?: boolean, missingOk?: boolean }} [options]
   */
  rm({ recursive = false, missingOk = false } = {}) {
    try {
      call('remove', this.#place, this.#wire(), recursive);
    } catch (error) {
      if (!(missingOk && error instanceof FileNotFoundError)) throw error;
    }
  }

  /**
   * @param {string | Path} target
   * @param {boolean} overwrite
   * @returns {Path}
   */
  #renameTo(target, overwrite) {
    const to = typeof target === 'string' ? this.#make(target) : target;
    if (!(to instanceof Path) || to.#place !== this.#place) throw new OSError(`cannot rename across places: ${to}`, 'EXDEV', 18);
    call('rename', this.#place, this.#wire(), to.#wire(), overwrite);
    return to;
  }

  /**
   * Renames this to `target` (in the same place); an existing one is replaced on POSIX only. Answers the new path.
   * @param {string | Path} target
   */
  rename(target) {
    return this.#renameTo(target, this.#flavour.paths === 'posix');
  }

  /** Renames this to `target`, replacing what is there. @param {string | Path} target */
  replace(target) {
    return this.#renameTo(target, true);
  }

  /** Where this link points. */
  readlink() {
    return this.#make(String(call('readLink', this.#place, this.#wire())));
  }

  /**
   * Makes this a symbolic link to `target`.
   * @param {string | Path} target
   * @param {boolean} [targetIsDirectory]
   */
  symlinkTo(target, targetIsDirectory = false) {
    call('symlink', this.#place, String(target), this.#wire(), targetIsDirectory);
  }

  /** @param {number} mode the permission bits */
  chmod(mode) {
    call('setMode', this.#place, this.#wire(), mode);
  }

  /**
   * Sets the times, in milliseconds since 1970 (`Date.now()`'s); the one left out stays.
   * @param {{ atime?: number, mtime?: number }} times
   */
  utime({ atime, mtime }) {
    call('setTimes', this.#place, this.#wire(), timeModel(atime), timeModel(mtime));
  }

  /** Makes an empty file, or brings the times of the one there to now. @param {{ existOk?: boolean }} [options] */
  touch({ existOk = true } = {}) {
    if (this.exists()) {
      if (!existOk) throw new FileExistsError(`${this} exists`);
      const now = Date.now();
      this.utime({ atime: now, mtime: now });
    } else {
      call('writeFile', this.#place, this.#wire(), new Uint8Array(0), { atomic: false, parents: false });
    }
  }

  /**
   * Copies this file, or this folder and what it holds, to `target`, which may be in another place; a file replaces one that is there.
   * Answers the target.
   * @param {string | Path} target
   * @returns {Path}
   */
  copy(target) {
    const to = typeof target === 'string' ? this.#make(target) : target;
    if (this.stat().isDir()) {
      to.mkdir({ parents: true, existOk: true });
      for (const child of this.iterdir()) child.copy(to.joinpath(child.name));
      return to;
    }
    to.writeBytes(this.readBytes());
    tick();
    return to;
  }

  [Symbol.for('nodejs.util.inspect.custom')]() {
    return `Path(${JSON.stringify(this.toString())}, ${this.#flavour.paths}, ${this.#place || 'default'})`;
  }
}
