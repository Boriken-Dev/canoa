// `providersOf`, `service` and `Client`, over a stand-in for what Guatiao's `guatiao/host` answers (a real one needs a host that loaded the
// code: crates/canoa-host/tests/script_providers.rs runs that) and a stand-in `host_reach` that names the services.
import assert from 'node:assert/strict';
import test from 'node:test';

import * as kinds from '../src/kinds.js';
import { forgetHosts, host } from '../src/host.js';
import { bound } from '../src/reach.js';
import { Client, UnknownServiceError, providersOf, service, services, useHost } from '../src/services.js';

class StoreClient extends Client {
  static kind = kinds.ConfigStore;
  describe() {
    return this.invoke('describe', false);
  }
  read() {
    return this.invoke('read', true);
  }
  revision() {
    return this.invoke('revision', true);
  }
  defaultRevision() {
    return 'default';
  }
}

const value = (data) => ({ toJS: () => data });

const view = (key, available = true) => ({
  key,
  kinds: ['config_store'],
  displayName: key,
  version: '1',
  whyNot: () => (available ? null : 'not here'),
});

/** A table of `config_store`: `read` takes the lent reach, which is how the client's filling of it is seen. */
const table = (has = () => true) => ({
  kind: kinds.ConfigStore,
  calls: [],
  has,
  describe: () => value({ title: 'Memory' }),
  read(given) {
    this.calls.push(given);
    return value({});
  },
  revision: () => 'never called',
});

const reach = {
  scope: () => ({ kind: 'host', name: null, place: 'here', route: 'test' }),
  places: () => [{ name: 'here', title: 'here', os: 'linux', arch: 'x86_64', paths: 'posix', local: true, state: 'ready' }],
  services: () => value([{ name: 'store', kind: 'config_store', provider: 'memory', title: null, extension: 'demo' }]),
  service(name) {
    if (name !== 'store') throw Object.assign(new Error(`not_found: no service ${name}`), { name: 'NotFound' });
    return value({ name, kind: 'config_store', provider: 'memory', title: null, extension: 'demo' });
  },
};

function fakeHost(remote = table()) {
  const seen = { bound: [] };
  useHost({
    providers: (kind) => {
      assert.equal(kind, kinds.ConfigStore);
      return [view('memory'), view('broken', false)];
    },
    get: (key) => {
      if (key !== 'memory') throw new Error(`no provider is filed under ${key}`);
      return view(key);
    },
    bind: (given, kind) => {
      seen.bound.push([given.key, kind]);
      return remote;
    },
  });
  return seen;
}

test.afterEach(() => useHost(undefined));

test('the providers of a kind are listed with what they declare and whether they run', () => bound(reach, () => {
  fakeHost();
  const found = providersOf(StoreClient);
  assert.deepEqual(
    found.map((p) => [p.key, p.available(), p.whyNot()]),
    [['memory', true, undefined], ['broken', false, 'not here']],
  );
  assert.deepEqual(found[0].kinds, ['config_store']);
  assert.ok(found[0].serves('config_store'));
}));

test('a client fills the lent reach and answers plain data', () => bound(reach, () => {
  const remote = table();
  fakeHost(remote);
  const client = providersOf(StoreClient)[0].client();
  assert.ok(client instanceof StoreClient);
  assert.deepEqual(client.describe(), { title: 'Memory' });
  assert.deepEqual(client.read(), {});
  assert.deepEqual(remote.calls, [reach]);
}));

test('a slot the provider left unfilled runs the kinds default', () => bound(reach, () => {
  fakeHost(table((slot) => slot !== 'revision'));
  assert.equal(providersOf(StoreClient)[0].client().revision(), 'default');
}));

test('an object a slot answers is a client of its kind', () => bound(reach, () => {
  fakeHost();
  const client = providersOf(StoreClient)[0].client();
  const handle = { kind: { name: 'spawned_process' }, destroy() {} };
  const made = client.answered(handle);
  assert.ok(made instanceof Client);
  assert.equal(made.remote, handle);
}));

test('a service is found by name and bound as the kind it declares', () => bound(reach, () => {
  const seen = fakeHost();
  const client = service('store', StoreClient);
  assert.ok(client instanceof StoreClient);
  assert.deepEqual(seen.bound, [['memory', kinds.ConfigStore]]);
  assert.ok(service('store', undefined) instanceof Client);
}));

test('a service nobody declares or of another kind is refused', () => bound(reach, () => {
  fakeHost();
  assert.throws(() => service('missing', undefined), UnknownServiceError);
  assert.throws(() => service('store', 'notifier'), /not a notifier/);
  assert.throws(() => providersOf('no_such_kind'), /no kind is known/);
}));

test('the lookups use the reach of the call in progress and fail outside one', () => {
  fakeHost();
  assert.throws(() => services(), /no host call in progress/);
  assert.throws(() => service('store'), /no host call in progress/);
  assert.throws(() => providersOf(StoreClient), /no host call in progress/);
  bound(reach, () => {
    assert.deepEqual(services().map((o) => o.name), ['store']);
    assert.deepEqual(host().services().map((o) => o.name), ['store']);
    assert.ok(host().service('store', StoreClient) instanceof StoreClient);
    assert.equal(host().providersOf(StoreClient).length, 2);
  });
  forgetHosts();
  assert.throws(() => host().services(), /no host call in progress/);
});
