// `host().egress(id)` over a stand-in reach whose egresses answer in this thread: the host's answer decides which ids exist, the
// SDK sends by the egress it was given, and never by the call's own route.
import assert from 'node:assert/strict';
import test from 'node:test';

import { NotFound } from 'guatiao';

import * as kinds from '../src/kinds.js';
import { UnknownEgressError, UnknownProviderError, egress, forgetHosts, host, provider } from '../src/index.js';
import { bound } from '../src/reach.js';
import { Client, useHost } from '../src/services.js';

const value = (data) => ({ toJS: () => data });

/** An egress that records what it sent and answers `by` as the body. */
function handle(id, by, log) {
  let destroyed = false;
  return {
    describe: () => value({ id, title: id || 'own', route: `the route ${id || 'of the scope'}` }),
    fetch(request) {
      assert.equal(destroyed, false, 'used after destroy');
      log.push({ egress: id, method: request.method, url: request.url });
      return value({ head: { status: 200, reason: 'OK', headers: [], url: request.url }, body: new TextEncoder().encode(by) });
    },
    begin: () => {
      throw new Error('the test makes no exchange');
    },
    destroy() {
      destroyed = true;
      log.push({ destroyed: id });
    },
  };
}

/** A reach whose own route is `corp` and that shares `granted` with the scope. */
function reachFor(log) {
  return {
    scope: () => ({ kind: 'account', name: 'work', place: 'here', route: "the account's route" }),
    places: () => [{ name: 'here', title: 'here', os: 'linux', arch: 'x86_64', paths: 'posix', local: true, state: 'ready' }],
    egress(id) {
      if (id === '' || id === 'corp') return handle('corp', 'by corp', log);
      if (id === 'granted') return handle('granted', 'by granted', log);
      throw new NotFound(`not_found: no egress ${id}`);
    },
  };
}

test.afterEach(() => {
  forgetHosts();
  useHost(undefined);
});

test('the scope\'s own egress is given with no id or by its own id, and a request leaves by it alone', () => {
  const log = [];
  bound(reachFor(log), () => {
    for (const id of [undefined, '', 'corp']) {
      const own = host().egress(id);
      assert.equal(own.id, 'corp');
      assert.equal(own.route, 'the route corp');
      assert.equal(own.http.get('http://origin.test/x').text(), 'by corp');
      own.close();
    }
  });
  assert.deepEqual(
    log.filter((entry) => entry.egress).map((entry) => `${entry.egress} ${entry.method} ${entry.url}`),
    Array(3).fill('corp GET http://origin.test/x'),
  );
});

test('a route the person shared is given, and fetch, post and the standard fetch go out by it', async () => {
  const log = [];
  await bound(reachFor(log), async () => {
    const shared = egress('granted');
    assert.equal(shared.http.post('http://origin.test/p', 'body').text(), 'by granted');
    assert.equal(await (await shared.fetch('http://origin.test/f')).text(), 'by granted');
    assert.equal(shared.http.request('GET', 'http://origin.test/r').status, 200);
  });
  assert.deepEqual(
    log.filter((entry) => entry.egress).map((entry) => `${entry.egress} ${entry.method}`),
    ['granted POST', 'granted GET', 'granted GET'],
  );
});

test('a route the host will not give is the same refusal as one it does not have', () => {
  const log = [];
  bound(reachFor(log), () => {
    const said = ['corp-2', 'ghost'].map((id) => {
      try {
        host().egress(id);
      } catch (error) {
        assert.ok(error instanceof UnknownEgressError, String(error));
        return error.message.replace(id, 'ID');
      }
      throw new Error(`${id} was given`);
    });
    assert.equal(said[0], said[1]);
    assert.match(said[0], /no egress ID/);
  });
  assert.deepEqual(log, [], 'nothing was sent');
});

test('a closed egress lets go of the host\'s object and refuses another request', () => {
  const log = [];
  bound(reachFor(log), () => {
    const own = egress();
    own.close();
    assert.throws(() => own.http, UnknownEgressError);
    assert.throws(() => own.fetch('http://origin.test/x'), UnknownEgressError);
  });
  assert.deepEqual(log, [{ destroyed: 'corp' }]);
});

test('egress works only while the host is calling a slot', () => {
  assert.throws(() => egress(), /no host call in progress/);
});

class StoreClient extends Client {
  static kind = kinds.ConfigStore;
}

test('provider binds the loaded provider of the id as the kind and refuses another kind or an unknown id', () => {
  const seen = [];
  useHost({
    get: (key) => {
      if (key !== 'memory') throw new Error(`no provider is filed under ${key}`);
      return { key, kinds: ['config_store'] };
    },
    bind: (view, kind) => {
      seen.push([view.key, kind]);
      return { kind };
    },
  });
  bound(reachFor([]), () => {
    assert.ok(provider(StoreClient, 'memory') instanceof StoreClient);
    assert.ok(host().provider('config_store', 'memory') instanceof Client);
    assert.deepEqual(seen.map((entry) => entry[0]), ['memory', 'memory']);
    assert.throws(() => provider('notifier', 'memory'), UnknownProviderError);
    assert.throws(() => provider('config_store', 'gone'), UnknownProviderError);
    // An egress is the host's to give for the call's scope: it is no loaded provider.
    assert.throws(() => provider('egress', 'corp'), UnknownProviderError);
  });
});
