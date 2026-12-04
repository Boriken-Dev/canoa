// `host().secret(id)`: the value of one secret of the host's store, for a provider that needs it (a key, a password).
//
//   const key = host().secret('work-key');     // a string: use it, then let it go
//
// The host decides which secrets the call may read: the ones its own account's settings name (`{secret:ID}`, a `password_secret`)
// and the ones the person shared with its scope (`[host.secrets.ID] share_with`). Any other, and one the store does not hold, raises
// `UnknownSecretError`, the same for both. A store that is locked raises `SecretUnavailableError` with `locked` true: the host does
// not ask the person from inside a call.
//
// A string cannot be wiped: keep the value in a variable for as long as it is needed and no longer, and never write it to a log, a
// reply the person did not ask for or a file.
import { SecretUnavailableError, UnknownSecretError } from './errors.js';
import { call } from './reach.js';

/**
 * The value of the secret `id` for the call in progress.
 * @param {string} id
 * @returns {string}
 */
export function readSecret(id) {
  /** @type {any} */
  let value;
  try {
    value = call('secret', id);
  } catch (error) {
    const text = String(/** @type {any} */ (error)?.message ?? error);
    if (/** @type {any} */ (error)?.code === 'ENOENT' || /(^|: )no secret /.test(text)) throw new UnknownSecretError(text);
    // `unavailable` is a word of the environment's, so the SDK has already made it a ConnectionError and dropped the word.
    if (/^locked: /.test(text)) throw new SecretUnavailableError(text, true);
    if (/** @type {any} */ (error)?.name === 'ConnectionError') throw new SecretUnavailableError(text, false);
    throw error;
  }
  return typeof value === 'string' ? value : String(value?.expose?.() ?? value);
}
