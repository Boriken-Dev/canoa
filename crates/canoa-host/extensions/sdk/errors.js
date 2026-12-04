// The errors a provider's calls through the host raise, by the words the host's failures start with (`not_found: ...`, `timeout: ...`).
// The names are the ones Python's SDK raises, since both SDKs read the same words; each carries a POSIX `code` (`ENOENT`) and its
// `errno`, as a Node error does.
import { BadValue, Busy, Gone, GuatiaoError, NotFound, Unsupported } from 'guatiao';

/** A failure of the system a call reached: a file, a program, the network. `code` is the POSIX name, `errno` its number. */
export class OSError extends Error {
  /**
   * @param {string} message
   * @param {string} [code]
   * @param {number} [errno]
   */
  constructor(message, code = 'EIO', errno = 5) {
    super(message);
    this.name = 'OSError';
    /** @type {string} */
    this.code = code;
    /** @type {number} */
    this.errno = errno;
  }
}

/** The path names nothing. */
export class FileNotFoundError extends OSError {
  /** @param {string} message */
  constructor(message) {
    super(message, 'ENOENT', 2);
    this.name = 'FileNotFoundError';
  }
}

/** The person's account, or the grant the host works under, does not allow it. */
export class PermissionError extends OSError {
  /** @param {string} message */
  constructor(message) {
    super(message, 'EACCES', 13);
    this.name = 'PermissionError';
  }
}

/** The path is already taken. */
export class FileExistsError extends OSError {
  /** @param {string} message */
  constructor(message) {
    super(message, 'EEXIST', 17);
    this.name = 'FileExistsError';
  }
}

/** A step of the path is a file, not a folder. */
export class NotADirectoryError extends OSError {
  /** @param {string} message */
  constructor(message) {
    super(message, 'ENOTDIR', 20);
    this.name = 'NotADirectoryError';
  }
}

/** The path is a folder where a file was asked for. */
export class IsADirectoryError extends OSError {
  /** @param {string} message */
  constructor(message) {
    super(message, 'EISDIR', 21);
    this.name = 'IsADirectoryError';
  }
}

/** A step took longer than its time. */
export class TimeoutError extends OSError {
  /** @param {string} message */
  constructor(message) {
    super(message, 'ETIMEDOUT', 110);
    this.name = 'TimeoutError';
  }
}

/** A connection was refused, a route did not open, or the host was gone. */
export class ConnectionError extends OSError {
  /** @param {string} message */
  constructor(message) {
    super(message, 'ECONNREFUSED', 111);
    this.name = 'ConnectionError';
  }
}

/** The server's certificate or the TLS handshake failed. */
export class TlsError extends OSError {
  /** @param {string} message */
  constructor(message) {
    super(message, 'ETLS', 0);
    this.name = 'TlsError';
  }
}

/** The call would have to wait. */
export class BlockingIOError extends OSError {
  /** @param {string} message */
  constructor(message) {
    super(message, 'EAGAIN', 11);
    this.name = 'BlockingIOError';
  }
}

/** The place or the host does not offer what was asked. */
export class NotImplementedError extends Error {
  /** @param {string} message */
  constructor(message) {
    super(message);
    this.name = 'NotImplementedError';
  }
}

/** An argument the host or the SDK refused as not meaning anything. */
export class ValueError extends Error {
  /** @param {string} message */
  constructor(message) {
    super(message);
    this.name = 'ValueError';
  }
}

/** `env(name)` named an environment the host does not have. */
export class UnknownPlaceError extends Error {
  /** @param {string} message */
  constructor(message) {
    super(message);
    this.name = 'UnknownPlaceError';
  }
}

/** @type {Record<string, (message: string) => Error>} */
const WORDS = {
  not_found: (m) => new FileNotFoundError(m),
  denied: (m) => new PermissionError(m),
  outside_root: (m) => new PermissionError(m),
  exists: (m) => new FileExistsError(m),
  not_a_directory: (m) => new NotADirectoryError(m),
  is_a_directory: (m) => new IsADirectoryError(m),
  not_empty: (m) => new OSError(m, 'ENOTEMPTY', 39),
  invalid: (m) => new OSError(m, 'EINVAL', 22),
  io: (m) => new OSError(m, 'EIO', 5),
  crosses_devices: (m) => new OSError(m, 'EXDEV', 18),
  too_large: (m) => new OSError(m, 'EFBIG', 27),
  timeout: (m) => new TimeoutError(m),
  connect: (m) => new ConnectionError(m),
  proxy: (m) => new ConnectionError(m),
  route: (m) => new ConnectionError(m),
  unavailable: (m) => new ConnectionError(m),
  tls: (m) => new TlsError(m),
  unsupported: (m) => new NotImplementedError(m),
};

/**
 * The error a failure of the host's reach stands for: `FileNotFoundError` for `not_found`, `TimeoutError` for `timeout`, and so on. The
 * words are the environment's (`not_found`, `denied`, `outside_root`, `exists`, `not_a_directory`, `is_a_directory`, `not_empty`,
 * `invalid`, `unsupported`, `io`, `crosses_devices`) and HTTP's (`timeout`, `connect`, `tls`, `proxy`, `route`, `too_large`). Anything
 * that is not a failure of the host is returned as it is.
 * @param {unknown} error
 * @returns {unknown}
 */
export function translate(error) {
  if (!(error instanceof GuatiaoError)) return error;
  const message = String(error.message ?? '');
  const colon = message.indexOf(': ');
  const word = colon > 0 ? message.slice(0, colon) : '';
  const rest = colon > 0 ? message.slice(colon + 2) : message;
  const make = WORDS[word];
  if (make) return make(rest);
  if (error instanceof Unsupported) return new NotImplementedError(rest);
  if (error instanceof NotFound) return new FileNotFoundError(message);
  if (error instanceof Gone) return new ConnectionError(message);
  if (error instanceof BadValue) return new ValueError(message);
  if (error instanceof Busy) return new BlockingIOError(message);
  return new OSError(message);
}

/**
 * Whether `error` is the host saying a handle it lent for the call is gone.
 * @param {unknown} error
 */
export function isGone(error) {
  return error instanceof Gone;
}

/** `host().egress(id)` named a route the host will not give this call: it has none of that name, or it is not shared with the call's scope. */
export class UnknownEgressError extends Error {
  /** @param {string} message */
  constructor(message) {
    super(message);
    this.name = 'UnknownEgressError';
  }
}

/** `host().secret(id)` named a secret the host will not give this call: the store holds none of that id, or the call's scope may not read it. */
export class UnknownSecretError extends Error {
  /** @param {string} message */
  constructor(message) {
    super(message);
    this.name = 'UnknownSecretError';
  }
}

/** The store that holds a secret this call may read is locked (`locked` is true) or did not answer. The host asked no one. */
export class SecretUnavailableError extends Error {
  /**
   * @param {string} message
   * @param {boolean} locked
   */
  constructor(message, locked) {
    super(message);
    this.name = 'SecretUnavailableError';
    this.locked = locked;
  }
}
