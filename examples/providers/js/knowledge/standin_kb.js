// Knowledge providers written in JavaScript: a fixed corpus of three pages, so the knowledge tools have something besides the
// overlays' own files to search. Offered to the host like any extension's, `js_docs` is searched by every connection and can be read,
// and `js_handbook` only by connections that apply the overlay `team`.
import { KbProvider } from '../../../../bindings/js/canoa-sdk/src/knowledge.js';

/** @type {Record<string, [string, string]>} */
const PAGES = {
  'docs/canoes': ['Canoes', 'A canoe is paddled kneeling or sitting, with a single blade.'],
  'docs/rivers': ['Rivers', 'A river runs downhill; read the water before you paddle it.'],
  'docs/bread': ['Bread', 'Bread rises when the dough rests in a warm kitchen.'],
};

/**
 * The share of the query's words the page says.
 * @param {string} query
 * @param {string} text
 */
const score = (query, text) => {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  return words.length ? words.filter((word) => text.toLowerCase().includes(word)).length / words.length : 0;
};

export class Docs extends KbProvider {
  static provider = 'js_docs';
  static title = 'Fixed docs (JavaScript)';
  static help = 'Three pages that never change.';

  /**
   * @param {string} query
   * @param {number} limit
   * @param {string[]} _overlays
   * @returns {import('../../../../bindings/js/canoa-sdk/src/knowledge.js').Hit[]}
   */
  find(query, limit, _overlays) {
    return Object.entries(PAGES)
      .map(([reference, [title, text]]) => ({ title, text, reference, score: score(query, text) }))
      .filter((hit) => hit.score > 0)
      .sort((a, b) => b.score - a.score)
      .slice(0, limit);
  }

  /**
   * @param {string} reference
   * @returns {import('../../../../bindings/js/canoa-sdk/src/knowledge.js').Document}
   */
  document(reference) {
    const [title, text] = PAGES[reference];
    return { title, text };
  }
}

export class Handbook extends KbProvider {
  static provider = 'js_handbook';
  static title = 'Team handbook (JavaScript)';
  static overlays = ['team'];

  /**
   * @param {string} _query
   * @param {number} _limit
   * @param {string[]} overlays
   * @returns {import('../../../../bindings/js/canoa-sdk/src/knowledge.js').Hit[]}
   */
  find(_query, _limit, overlays) {
    return [{ title: 'Handbook', text: `asked for ${overlays.join(',')}`, reference: 'handbook/index', score: 1 }];
  }
}
