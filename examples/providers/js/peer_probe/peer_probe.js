// A catalog generator that asks its host which providers the host has loaded, so a test can see what a script reaches. Its catalog has two
// skills, each described by the sorted keys of the providers one kind has: `mail` (the kind `mail_backend`, which the host's own libraries
// serve) and `own` (the kind `catalog_generator`, which this library serves too).
import { providers } from 'guatiao/host';

import { CatalogGenerator, release } from '../../../../bindings/js/canoa-sdk/src/content.js';

export class PeerProbeJs extends CatalogGenerator {
  static generator = 'peer_probe_js';
  static title = 'Peer probe';
  static types = ['skills'];
  /** @type {'required' | 'optional' | 'absent'} */ static reads = 'absent';

  /**
   * @param {unknown} _request
   * @param {{ destroy(): void }} spawner
   * @param {{ destroy(): void }} content
   */
  generate(_request, spawner, content) {
    release(spawner);
    release(content);
    /** @param {string} kind */
    const keys = (kind) => providers(kind).map((/** @type {{key: string}} */ view) => view.key).sort();
    const skills = [
      { name: 'mail', description: JSON.stringify(keys('mail_backend')), source: 'owner/repo' },
      { name: 'own', description: JSON.stringify(keys('catalog_generator')), source: 'owner/repo' },
    ];
    return JSON.stringify({ skills });
  }
}
