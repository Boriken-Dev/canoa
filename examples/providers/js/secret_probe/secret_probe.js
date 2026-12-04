// An account provider that asks the host for secrets by id.
//
// `host().secret(id)` is the value of a secret of the host's store, which the host gives only to the scope that owns it (an account
// whose settings name it as `{secret:ID}`) or one the person shared it with (`[host.secrets.ID] share_with`), and otherwise answers as
// it answers a secret the store does not hold. The usage reading reports, for each id asked, the error's name and words, or the
// length and a checksum of what it was given: the value itself is never put in a reply.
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

const KIND = 'secret-probe';
const METHOD = 'probe-secrets';
const IDS = ['own-key', 'theirs', 'shared', 'unnamed', 'ghost'];

/** @param {string} id */
function attempt(id) {
  try {
    const value = host().secret(id);
    let sum = 0;
    for (const char of value) sum += char.codePointAt(0) ?? 0;
    return `ok:${value.length}:${sum}`;
  } catch (error) {
    return `${/** @type {Error} */ (error).name}: ${/** @type {Error} */ (error).message}`;
  }
}

export class Accounts extends AccountProvider {
  static title = 'Secret probe accounts';
  static description = 'An account provider whose usage reading asks the host for secrets and reports what each answer was.';
  static offeredKinds = [
    accountKind({
      id: KIND,
      title: 'Secret probe',
      description: 'An address, and a setting that may name a secret of the host.',
      settings: {
        type: 'object',
        properties: { base_url: { type: 'string', format: 'uri' }, token_ref: { type: 'string' }, api_key: credentialSchema() },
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
      title: 'Probe secrets',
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
    return usageUnsupported(IDS.map((id) => `${id}=${attempt(id)}`).join(' | '), account?.id);
  }
}
