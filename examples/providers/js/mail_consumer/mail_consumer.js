// A catalog generator that calls the mail backends the host has loaded, through the SDK of the kinds canoa-mail defines.
//
// Each skill of the catalog it answers is the result of one step, as JSON in its description: the backends the host lists and what they
// say they are (`providersOf`), the mailbox of the one the entry names (`validate` and `open`, then the mailbox's `folders`, `search`,
// `read` and `thread`, and a `sendMessage` the backend left to the kind's default), and a lookup of a service no extension declares
// (`service`).
//
// A JavaScript slot is lent the host's reach as its last argument and names it: `host(reach)` finds the providers through it and
// Guatiao's `guatiao/host`.
import { Unsupported } from 'guatiao';

import { CatalogGenerator, fieldsOf, releaseSpawner } from '../../../../bindings/js/canoa-sdk/src/index.js';
import { MailBackendClient, host } from '../../../../extensions/canoa-mail/bindings/js/canoa-mail-sdk/src/index.js';

const OWNER = 'ana@example.org';

/**
 * The catalog of the steps' results; a step that throws is its error's class and text.
 * @param {Record<string, () => unknown>} steps
 */
function catalog(steps) {
  const skills = Object.entries(steps).map(([name, step]) => {
    let result;
    try {
      result = step();
    } catch (error) {
      result = { raised: /** @type {any} */ (error)?.constructor?.name ?? 'Error', text: String(/** @type {any} */ (error)?.message ?? error) };
    }
    return { name, description: JSON.stringify(result), source: 'owner/repo' };
  });
  return JSON.stringify({ skills });
}

/** The steps, through `host(reach).providersOf(MailBackendClient)` and `service`. */
export class MailConsumer extends CatalogGenerator {
  static generator = 'mail_consumer_js';
  static title = 'Mail consumer (JavaScript)';
  static types = ['skills'];
  static reads = /** @type {'absent'} */ ('absent');

  /**
   * @param {any} request
   * @param {any} spawner
   * @param {any} content
   * @param {any} [reach] the host's reach this call was lent
   */
  generate(request, spawner, content, reach) {
    releaseSpawner(spawner);
    releaseSpawner(content);
    const wanted = String(fieldsOf(request).backend ?? 'standin');
    const here = host(reach);

    const backends = () =>
      here
        .providersOf(MailBackendClient)
        .map((provider) => ({ id: provider.client().describe().id, available: provider.available() }))
        .sort((a, b) => (a.id < b.id ? -1 : 1));

    const mailbox = () => {
      for (const provider of here.providersOf(MailBackendClient)) {
        const backend = provider.client();
        if (backend.describe().id !== wanted) continue;
        const settings = JSON.stringify({ owner: OWNER });
        const prepared = backend.validate({ settings, has_secret: false });
        const box = backend.open({ settings, timeout_secs: 5 });
        const found = box.search({ text: 'lunch', limit: 10 });
        let send = 'sent';
        try {
          box.sendMessage({ body: 'hi', to: [] });
        } catch (error) {
          if (!(error instanceof Unsupported)) throw error;
          send = 'unsupported';
        }
        return {
          details: prepared.details,
          folders: box.folders().map((/** @type {{name: string}} */ folder) => folder.name),
          found: found.total,
          first: box.read(found.items[0].id).body,
          thread: box.thread(found.items[0]).map((/** @type {{id: string}} */ item) => item.id),
          send,
        };
      }
      return { raised: 'RangeError', text: `no backend ${wanted}` };
    };

    const missing = () => {
      try {
        here.service('no-such-service');
      } catch (error) {
        return { lookup: /** @type {any} */ (error)?.name === 'UnknownServiceError', text: String(/** @type {any} */ (error)?.message) };
      }
      return { lookup: false, text: 'no error' };
    };

    return catalog({ backends, mailbox, missing });
  }
}
