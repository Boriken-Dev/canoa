// What the `extension_contribution` and `host_daemon` base classes answer from the small methods an author overrides, and the models'
// shape on the wire (crates/canoa/include/canoa.contribution.schemas.json, canoa.host_daemon.schemas.json), from the SDK's classes alone.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

import { BadValue, Unsupported } from 'guatiao';

import {
  DaemonDecl,
  EnvOp,
  ExtensionContribution,
  HostDaemon,
  Need,
  Ready,
  Restart,
  ServiceDecl,
  contribution,
  nested,
} from '../src/contribution.js';

const include = new URL('../../../../crates/canoa/include/', import.meta.url);
const schema = (/** @type {string} */ file, /** @type {string} */ name) => JSON.parse(readFileSync(new URL(file, include), 'utf8'))[name];

/** Every key `data` has is one the schema names, and every required one is there. */
function keysFit(/** @type {Record<string, unknown>} */ data, /** @type {string} */ file, /** @type {string} */ name) {
  const described = schema(file, name);
  for (const key of Object.keys(data)) assert.ok(key in described.properties, `${name} has no ${key}`);
  for (const key of described.required ?? []) assert.ok(key in data, `${name} lacks ${key}`);
}

class Beacon extends ExtensionContribution {
  static extension = 'beacon';
  static title = 'Beacon';
  /** @param {import('../src/contribution.js').ContributeRequest} request */
  env(request) {
    return [
      EnvOp.set('BEACON_REGION', request.settings.region ?? 'home'),
      EnvOp.setDefault('BEACON_MODE', 'quiet'),
      EnvOp.prepend('PATH', '/opt/beacon/bin', { scope: ['agents'] }),
      EnvOp.append('PATH', '/opt/beacon/extra', { places: ['*'] }),
      EnvOp.remove('BEACON_OLD'),
      EnvOp.fromSecret('BEACON_TOKEN', 'beacon_token'),
      EnvOp.fromTemplate('BEACON_URL', 'http://127.0.0.1:{port}/{secret:beacon_token}'),
    ];
  }
  defaults() {
    return nested('network.routes.beacon', { provider: 'manual' });
  }
  enforced() {
    return nested('host.web.office', true);
  }
  shared() {
    return { endpoint: '127.0.0.1:1' };
  }
  services() {
    return [ServiceDecl.of('beacon.relay', 'notifier', 'beacon_notifier', 'Beacon relay')];
  }
  daemons() {
    return [
      DaemonDecl.of('relay', 'beacon_relay', {
        title: 'The relay',
        required: true,
        needs: [Need.secret('token', "The relay's token", 'beacon_token', { blocks: ['daemon:beacon/relay'], required: true })],
      }),
    ];
  }
  needs() {
    return [Need.setting('region', 'A region', 'ext.beacon.region')];
  }
}

const asked = (/** @type {Record<string, any>} */ settings = {}) => ({ os: 'linux', arch: 'x86_64', settings });

test('a contribution answers each part the methods give', () => {
  const answer = new Beacon().contribute(asked({ region: 'north' }));
  keysFit(answer, 'canoa.contribution.schemas.json', 'Contribution');
  assert.deepEqual(answer.env[0], { name: 'BEACON_REGION', action: 'set', value: 'north', scope: [], places: [] });
  assert.deepEqual(
    answer.env.map((/** @type {{action: string}} */ each) => each.action),
    ['set', 'set_default', 'prepend', 'append', 'remove', 'set', 'set'],
  );
  assert.deepEqual(answer.env[2].scope, ['agents']);
  assert.deepEqual(answer.env[3].places, ['*']);
  assert.deepEqual(answer.env[4], { name: 'BEACON_OLD', action: 'remove', scope: [], places: [] });
  assert.equal(answer.env[5].secret, 'beacon_token');
  assert.ok(!('value' in answer.env[5]));
  assert.ok(answer.env[6].template.endsWith('{secret:beacon_token}'));
  assert.deepEqual(answer.defaults, { network: { routes: { beacon: { provider: 'manual' } } } });
  assert.deepEqual(answer.enforced, { host: { web: { office: true } } });
  assert.deepEqual(answer.shared, { endpoint: '127.0.0.1:1' });
  assert.deepEqual(answer.services, [{ name: 'beacon.relay', kind: 'notifier', provider: 'beacon_notifier', title: 'Beacon relay' }]);
  assert.deepEqual(answer.daemons[0].needs[0], {
    id: 'token',
    title: "The relay's token",
    kind: 'secret',
    target: 'beacon_token',
    blocks: ['daemon:beacon/relay'],
    required: true,
  });
  assert.equal(answer.daemons[0].required, true);
  assert.deepEqual([answer.needs[0].kind, answer.needs[0].target], ['setting', 'ext.beacon.region']);
  for (const each of answer.env) keysFit(each, 'canoa.contribution.schemas.json', 'EnvOp');
  for (const each of answer.daemons) {
    keysFit(each, 'canoa.contribution.schemas.json', 'DaemonDecl');
    for (const needed of each.needs) keysFit(needed, 'canoa.contribution.schemas.json', 'Need');
  }
});

test('an extension describes itself from its static fields', () => {
  assert.deepEqual(new Beacon().describe(), { id: 'beacon', title: 'Beacon' });
  keysFit(new Beacon().describe(), 'canoa.contribution.schemas.json', 'ContributionInfo');
});

test('a contribution that gives nothing is empty tables and lists', () => {
  class Nothing extends ExtensionContribution {
    static extension = 'nothing';
    static title = 'Nothing';
  }
  assert.deepEqual(new Nothing().contribute(asked()), {
    env: [],
    defaults: {},
    enforced: {},
    shared: {},
    services: [],
    daemons: [],
    needs: [],
  });
});

test('the whole contribution can be answered at once', () => {
  class Whole extends ExtensionContribution {
    static extension = 'whole';
    static title = 'Whole';
    /** @param {{os: string}} request */
    contribution(request) {
      return contribution({ env: [EnvOp.set('WHOLE_OS', request.os)] });
    }
  }
  assert.equal(new Whole().contribute(asked()).env[0].value, 'linux');
});

test('a request that is not an object is refused', () => {
  assert.throws(() => new Beacon().contribute(/** @type {any} */ ([])), BadValue);
});

class Relay extends HostDaemon {
  static id = 'beacon_relay';
  /** @param {{settings: Record<string, any>}} request */
  program(request) {
    return request.settings.program ?? 'beacon-relay';
  }
  /** @param {{name: string}} request */
  args(request) {
    return ['--listen', '127.0.0.1:0', '--name', request.name];
  }
  env() {
    return [EnvOp.fromSecret('BEACON_CREDENTIAL', 'beacon_credential')];
  }
  workingDir() {
    return '/var/beacon';
  }
  ready() {
    return Ready.line('listening on 127.0.0.1:{port}', 5);
  }
  restart() {
    return Restart.by([100, 200], 3);
  }
  stopSeconds() {
    return 7;
  }
  generate() {
    return ['beacon_credential'];
  }
  publishes() {
    return contribution({
      env: [EnvOp.fromTemplate('BEACON_RELAY', '127.0.0.1:{port}')],
      shared: { endpoint: '127.0.0.1:{port}', credential: { secret: 'beacon_credential' } },
    });
  }
}

const planned = (/** @type {Record<string, any>} */ settings = {}) => ({ name: 'relay', os: 'linux', arch: 'x86_64', settings });

test('a daemon plans each part the methods give', () => {
  const plan = new Relay().plan(planned({ program: 'relay-bin' }));
  keysFit(plan, 'canoa.host_daemon.schemas.json', 'DaemonPlan');
  assert.equal(plan.program, 'relay-bin');
  assert.deepEqual(plan.args, ['--listen', '127.0.0.1:0', '--name', 'relay']);
  assert.equal(plan.env[0].secret, 'beacon_credential');
  assert.equal(plan.working_dir, '/var/beacon');
  assert.deepEqual(plan.ready, { probe: 'line', line: 'listening on 127.0.0.1:{port}', timeout_seconds: 5 });
  assert.deepEqual(plan.restart, { on_failure: true, backoff_ms: [100, 200], max: 3 });
  assert.equal(plan.stop_seconds, 7);
  assert.deepEqual(plan.generate, ['beacon_credential']);
  assert.equal(plan.publishes.env[0].template, '127.0.0.1:{port}');
  assert.deepEqual(plan.publishes.shared.credential, { secret: 'beacon_credential' });
  keysFit(plan.ready, 'canoa.host_daemon.schemas.json', 'Ready');
  keysFit(plan.restart, 'canoa.host_daemon.schemas.json', 'Restart');
});

test('a daemon that overrides only its program runs it at once and restarts it', () => {
  class Plain extends HostDaemon {
    program() {
      return 'plain';
    }
  }
  assert.deepEqual(new Plain().plan(planned()), {
    program: 'plain',
    args: [],
    env: [],
    ready: { probe: 'immediately', timeout_seconds: 0 },
    restart: { on_failure: true, backoff_ms: [] },
    stop_seconds: 0,
    generate: [],
    publishes: contribution(),
  });
});

test('a daemon that leaves out its program refuses when it is asked', () => {
  assert.throws(() => new HostDaemon().plan(planned()), Unsupported);
});

test('the readiness signals are the four the host knows', () => {
  assert.equal(Ready.immediately().probe, 'immediately');
  assert.deepEqual(Ready.tcp(8080), { probe: 'tcp', port: 8080, timeout_seconds: 0 });
  assert.deepEqual(Ready.http(8080, '/ok'), { probe: 'http', port: 8080, path: '/ok', timeout_seconds: 0 });
  assert.deepEqual(Restart.never(), { on_failure: false, backoff_ms: [] });
});

test('the needs are the five kinds', () => {
  const kinds = [Need.setting('a', 'A', 'ext.x.a'), Need.secret('b', 'B', 'b_secret', { detail: 'why' }), Need.unlock('c', 'C', 'vault'), Need.signIn('d', 'D', 'acct'), Need.route('e', 'E', 'office')];
  assert.deepEqual(kinds.map((each) => each.kind), ['setting', 'secret', 'unlock', 'sign_in', 'route']);
  assert.equal(kinds[1].detail, 'why');
});

test('nested writes a table at a dotted path', () => {
  assert.deepEqual(nested('a', 1), { a: 1 });
  assert.deepEqual(nested('a.b.c', { d: 1 }), { a: { b: { c: { d: 1 } } } });
});
