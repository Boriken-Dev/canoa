// An account provider that asks the host for egresses: the route its account's calls leave by, and the route `corp`.
//
// `host().egress()` is the route of the call's scope (an account's `route`, else the host's); `host().egress('corp')` is a route the
// host gives only to a scope the person shared it with (`[network.routes.corp] share_with`) and otherwise answers as it answers a route
// it does not have. The usage reading reports, for each, what a request to the account's address did: the status and body, or the
// error's name and words.
import {
  AccountProvider,
  accountKind,
  credentialSchema,
  loginMethod,
  loginOutcome,
  release,
  usageUnsupported,
} from '../../../../bindings/js/canoa-sdk/src/account.js';
import { host } from '../../../../bindings/js/canoa-sdk/src/host.js';
import { BadValue } from 'guatiao';

const KIND = 'egress-probe';
const METHOD = 'probe-address';

/** @param {string} id @param {string} address */
function attempt(id, address) {
  let egress;
  try {
    egress = host().egress(id);
  } catch (error) {
    return `${/** @type {Error} */ (error).name}: ${/** @type {Error} */ (error).message}`;
  }
  try {
    const reply = egress.http.get(`${address}/ping`);
    return `${reply.status}:${reply.text().trim()}`;
  } catch (error) {
    return `${/** @type {Error} */ (error).name}: ${/** @type {Error} */ (error).message}`;
  } finally {
    egress.close();
  }
}

export class Accounts extends AccountProvider {
  static title = 'Egress probe accounts';
  static description = 'An account provider whose usage reading asks the host for two egresses and reports what each did.';
  static offeredKinds = [
    accountKind({
      id: KIND,
      title: 'Egress probe',
      description: 'An address the probe asks, by the account\'s route and by the route corp.',
      settings: {
        type: 'object',
        properties: { base_url: { type: 'string', format: 'uri' }, api_key: credentialSchema() },
        required: ['base_url', 'api_key'],
        additionalProperties: false,
      },
      endpoints: [{ purpose: 'model_api', key: 'base_url' }],
      provides: ['openai-api'],
    }),
  ];
  static usageKinds = [KIND];
  static logins = [
    loginMethod({
      id: METHOD,
      title: 'Probe an address',
      produces: KIND,
      inputs: { type: 'object', properties: { base_url: { type: 'string', format: 'uri' } }, required: ['base_url'] },
    }),
  ];

  /** @param {{method?: string, inputs?: Record<string, unknown>}} request @param {any} spawner @param {any} prompter */
  login(request, spawner, prompter) {
    release(spawner, prompter);
    const asking = /** @type {any} */ (request)?.toJS ? /** @type {any} */ (request).toJS() : request;
    const address = asking?.inputs?.base_url;
    if (asking?.method !== METHOD || typeof address !== 'string' || !address) throw new BadValue('the probe needs an address');
    return loginOutcome({ kind: KIND, settings: { base_url: address }, credentials: { api_key: 'unused' }, label: 'probe' });
  }

  /** @param {any} query @param {any} spawner @param {any} keeper */
  usage(query, spawner, keeper) {
    release(spawner, keeper);
    const account = query?.toJS ? query.toJS().account : query?.account;
    const address = String(account?.settings?.base_url ?? '').replace(/\/+$/, '');
    return usageUnsupported(`own=${attempt('', address)} | corp=${attempt('corp', address)}`, account?.id);
  }
}
