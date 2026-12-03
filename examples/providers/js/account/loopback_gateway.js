// An account provider written in JavaScript: a gateway at an address, whose sign-in and model list ask the address a question.
//
// What a script asks the address, it asks through the host: `http` (and `fetch`) leave by the route the call's scope selected. The model list
// is asked for an account, so it leaves by the route that account names in canoa.cfg (`[host.accounts.NAME] route`), and by the host's
// own route when it names none; the sign-in is asked before the account exists, so it leaves by the host's. The address answers
// with one word, which the sign-in keeps as the key and the model list shows as the one model there is.
import {
  AccountProvider,
  accountKind,
  credentialSchema,
  loginMethod,
  loginOutcome,
  modelsListed,
  release,
  usageUnsupported,
} from '../../../../bindings/js/canoa-sdk/src/account.js';
import { http } from '../../../../bindings/js/canoa-sdk/src/http.js';
import { BadValue } from 'guatiao';

const KIND = 'loopback-gateway';
const METHOD = 'loopback-ask';
const STANDARD = 'openai-api';

/** @param {unknown} address */
function addressOf(address) {
  if (typeof address !== 'string' || !address) throw new BadValue('the address of the gateway is needed');
  return address.replace(/\/+$/, '');
}

export class Accounts extends AccountProvider {
  static title = 'Loopback gateway accounts';
  static description = 'An account provider whose sign-in and model list reach the gateway through the host.';
  static offeredKinds = [
    accountKind({
      id: KIND,
      title: 'Loopback gateway',
      description: 'An address and a key, for a gateway that speaks the OpenAI API.',
      settings: {
        type: 'object',
        properties: { base_url: { type: 'string', format: 'uri' }, api_key: credentialSchema() },
        required: ['base_url', 'api_key'],
        additionalProperties: false,
      },
      endpoints: [{ purpose: 'model_api', key: 'base_url' }],
      provides: [STANDARD],
    }),
  ];
  static usageKinds = [KIND];
  static logins = [
    loginMethod({
      id: METHOD,
      title: 'Ask the address',
      produces: KIND,
      inputs: { type: 'object', properties: { base_url: { type: 'string', format: 'uri' } }, required: ['base_url'] },
    }),
  ];

  /** @param {{method?: string, inputs?: Record<string, unknown>}} request @param {any} spawner @param {any} prompter */
  login(request, spawner, prompter) {
    release(spawner, prompter);
    const asking = /** @type {any} */ (request)?.toJS ? /** @type {any} */ (request).toJS() : request;
    if (asking?.method !== METHOD) throw new BadValue('the loopback gateway has no such way to sign in');
    const address = addressOf(asking?.inputs?.base_url);
    const reply = http.get(`${address}/login`);
    if (reply.status !== 200) throw new BadValue(`login refused: the address answered ${reply.status}`);
    const key = reply.text().trim();
    return loginOutcome({
      kind: KIND,
      settings: { base_url: address },
      credentials: { api_key: key },
      label: 'loopback',
    });
  }

  /** @param {any} query @param {any} spawner @param {any} keeper */
  models(query, spawner, keeper) {
    release(spawner, keeper);
    const account = query?.toJS ? query.toJS().account : query?.account;
    const address = addressOf(account?.settings?.base_url);
    const reply = http.get(`${address}/v1/models`);
    return modelsListed([{ id: reply.text().trim() }]);
  }

  /** @param {any} query @param {any} spawner @param {any} keeper */
  usage(query, spawner, keeper) {
    release(spawner, keeper);
    const account = query?.toJS ? query.toJS().account : query?.account;
    const address = addressOf(account?.settings?.base_url);
    const reply = http.get(`${address}/usage`);
    // The gateway keeps no plan: what it said is the reason, so a reader sees which path the question took.
    return usageUnsupported(`the gateway said ${reply.text().trim()}`, account?.id);
  }
}
