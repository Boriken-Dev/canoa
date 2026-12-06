// The `kb_provider` kind: knowledge an agent can search beside the overlays' own, served by an extension.
//
//   export class Wiki extends KbProvider {
//     static provider = 'wiki';
//     static title = 'Team wiki';
//     static overlays = ['team'];   // tied to this overlay; leave it empty for a provider every connection may search
//     find(query, limit, overlays) {
//       return [{ title: 'Deploys', text: 'How a release is deployed ...', reference: 'wiki/deploys', score: 0.9 }];
//     }
//     document(reference) {
//       return { title: 'Deploys', text: 'The whole page ...' };
//     }
//   }
//
// A provider describes itself (`provider`, `title`, `help`, `overlays`) and answers `find(query, limit, overlays)` with hits: each has
// a `title`, the `text` that matched, a `reference` the agent cites or opens it by, and a `score` from 0 to 1 that is comparable with
// other providers' scores. Override `document(reference)` as well and the agent can read what a hit names. A failure is an exception
// (`Gone` when the service cannot be reached): the host leaves the provider out of that answer with a note and does not fail the
// search.
import { Unsupported } from 'guatiao';

import * as kinds from './kinds.js';
import { dataOf } from './model.js';
import { Provider } from './slots.js';

/** One thing a provider found. @typedef {{title: string, text: string, reference: string, score: number}} Hit */

/** A document, read. @typedef {{title: string, text: string}} Document */

/**
 * What `search` answers: `found` and an optional note for the agent.
 * @param {Hit[]} found
 * @param {string} [note]
 */
export function hitsOf(found, note) {
  return dataOf({ hits: found.map((hit) => ({ ...hit, score: Number(hit.score) })), note });
}

/**
 * Subclass it with `provider` (1 to 32 lower-case letters, digits and `_`) and `title`, and override `find`; override `document` too
 * and a hit can be read. `overlays` ties it to the overlays of canoa.cfg whose knowledge it covers; empty, it is global.
 */
export class KbProvider extends Provider {
  static kinds = [kinds.KbProvider];

  /** @type {string} */ static provider;
  /** @type {string} */ static title;
  /** @type {string | undefined} a line saying what it knows */ static help;
  /** @type {string[]} */ static overlays = [];

  /** The description, from the static fields; `reads` is true when `document` is overridden. */
  info() {
    const c = /** @type {typeof KbProvider} */ (this.constructor);
    return {
      id: c.provider,
      title: c.title,
      help: c.help,
      overlays: c.overlays,
      reads: this.document !== KbProvider.prototype.document,
    };
  }

  describe() {
    return dataOf(this.info());
  }

  /**
   * The hits for `query`, at most `limit`, best first. `overlays` are the overlays the connection applies that this provider covers.
   * @param {string} _query
   * @param {number} _limit
   * @param {string[]} _overlays
   * @returns {Hit[]}
   */
  find(_query, _limit, _overlays) {
    return [];
  }

  /**
   * The document a hit's `reference` names.
   * @param {string} _reference
   * @returns {Document}
   */
  document(_reference) {
    throw new Unsupported('this knowledge provider does not read documents');
  }

  /** @param {{query?: string, limit?: number | bigint, overlays?: string[]}} request */
  search(request) {
    return hitsOf(this.find(String(request?.query ?? ''), Number(request?.limit ?? 5), [...(request?.overlays ?? [])]));
  }

  /** @param {{reference?: string}} request */
  read(request) {
    return dataOf(this.document(String(request?.reference ?? '')));
  }
}
