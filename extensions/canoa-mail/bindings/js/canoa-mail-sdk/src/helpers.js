// What `canoa_mail::mail_backend` ships beside the kinds, for a backend written in JavaScript: the well-known folder names, a folder
// found by name, a subject without its reply prefixes, and the errors a backend refuses with.
import { BadValue, Gone, Internal } from 'guatiao';

export const FOLDER_INBOX = 'inbox';
export const FOLDER_SENT = 'sent';
export const FOLDER_DRAFTS = 'drafts';
export const FOLDER_ARCHIVE = 'archive';
export const FOLDER_DELETED = 'deleted';
export const FOLDER_JUNK = 'junk';

/** Every well-known folder name a query or a move accepts in place of a folder path. */
export const WELL_KNOWN_FOLDERS = [FOLDER_INBOX, FOLDER_SENT, FOLDER_DRAFTS, FOLDER_ARCHIVE, FOLDER_DELETED, FOLDER_JUNK];

/** What a refusal that means "the sign-in failed" starts with, so the host can tell it from any other failure of the backend. */
export const AUTH_REFUSED_PREFIX = 'sign-in refused: ';

const ALIASES = new Map([
  ['inbox', 'inbox'],
  ['sent', 'sentitems'],
  ['sent items', 'sentitems'],
  ['sentitems', 'sentitems'],
  ['drafts', 'drafts'],
  ['archive', 'archive'],
  ['deleted', 'deleteditems'],
  ['deleted items', 'deleteditems'],
  ['deleteditems', 'deleteditems'],
  ['trash', 'deleteditems'],
  ['junk', 'junkemail'],
  ['junk email', 'junkemail'],
  ['junkemail', 'junkemail'],
  ['spam', 'junkemail'],
  ['all', 'msgfolderroot'],
  ['msgfolderroot', 'msgfolderroot'],
]);

const REPLY_PREFIXES = ['re:', 'fw:', 'fwd:', 'aw:', 'wg:', 'rv:', 'tr:', 'sv:', 'vs:'];

/**
 * Whether `word` is 1 to 32 lower-case ASCII letters, digits or `_`: what a backend's id may be.
 * @param {string} word
 */
export const isValidId = (word) => /^[a-z0-9_]{1,32}$/.test(word);

/**
 * A well-known folder name as Exchange and Graph name its folder, or `undefined`.
 * @param {string} name
 * @returns {string | undefined}
 */
export const wellKnown = (name) => ALIASES.get(name.trim().toLowerCase());

/**
 * Resolves a folder by id, path, name or well-known alias (case-insensitive), preferring an exact path over a bare name that several
 * folders share. Throws `BadValue` when none matches or the bare name is ambiguous.
 * @param {Array<{id: string, path: string, name: string}>} folders
 * @param {string} named
 */
export function findFolder(folders, named) {
  const want = named.trim();
  const exact = folders.find((f) => f.id === want || f.path.toLowerCase() === want.toLowerCase());
  if (exact) return exact;
  const matches = folders.filter((f) => f.name.toLowerCase() === want.toLowerCase());
  if (matches.length === 1) return matches[0];
  if (matches.length === 0) throw new BadValue(`no folder is named ${want}`);
  throw new BadValue(`more than one folder is named ${want} (${matches.map((f) => f.path).join(', ')}): name a path`);
}

/**
 * `subject` without the prefixes replies and forwards add (`Re:`, `Fwd:`, `AW:` and the like), so a conversation's messages share one.
 * @param {string} subject
 */
export function plainSubject(subject) {
  let rest = subject.trim();
  for (;;) {
    const lower = rest.toLowerCase();
    const prefix = REPLY_PREFIXES.find((p) => lower.startsWith(p));
    if (prefix === undefined) return rest;
    rest = rest.slice(prefix.length).trimStart();
  }
}

/**
 * The refusal of a sign-in that failed: throw it from `open` or `validate`.
 * @param {string} why
 */
export const authRefused = (why) => new Internal(`${AUTH_REFUSED_PREFIX}${why}`);

/**
 * The refusal of a server that could not be reached.
 * @param {string} why
 */
export const unreachable = (why) => new Gone(why);
