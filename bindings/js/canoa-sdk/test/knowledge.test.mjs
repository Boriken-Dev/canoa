// What a knowledge provider describes about itself and answers, from the SDK's classes alone: no host and no native library.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { KbProvider, hitsOf } from '../src/knowledge.js';

test('a provider describes itself from its static fields and says it reads only when it overrides document', () => {
  class Search extends KbProvider {
    static provider = 'wiki';
    static title = 'Team wiki';
    static overlays = ['team'];
  }
  assert.deepEqual(new Search().describe(), { id: 'wiki', title: 'Team wiki', overlays: ['team'], reads: false });

  class Reads extends Search {
    static help = 'The wiki';
    document(reference) {
      return { title: 'Page', text: `page ${reference}` };
    }
  }
  const described = new Reads().describe();
  assert.equal(described.reads, true);
  assert.equal(described.help, 'The wiki');
});

test('a search answers the hits find gives, and read the document', () => {
  class Wiki extends KbProvider {
    static provider = 'wiki';
    static title = 'Wiki';
    find(query, limit, overlays) {
      return [{ title: 'Deploys', text: `${query} ${limit} ${overlays.join(',')}`, reference: 'wiki/deploys', score: 1 }];
    }
    document(reference) {
      return { title: 'Deploys', text: reference };
    }
  }
  const answer = new Wiki().search({ query: 'ship', limit: 3n, overlays: ['team'] });
  assert.deepEqual(answer, { hits: [{ title: 'Deploys', text: 'ship 3 team', reference: 'wiki/deploys', score: 1 }] });
  assert.deepEqual(new Wiki().read({ reference: 'wiki/deploys' }), { title: 'Deploys', text: 'wiki/deploys' });
  assert.deepEqual(hitsOf([], 'nothing'), { hits: [], note: 'nothing' });
});

test('a provider that does not override document refuses to read', () => {
  class Plain extends KbProvider {
    static provider = 'plain';
    static title = 'Plain';
  }
  assert.throws(() => new Plain().read({ reference: 'x' }), /does not read/);
  assert.deepEqual(new Plain().search({ query: 'x', limit: 1 }), { hits: [] });
});
