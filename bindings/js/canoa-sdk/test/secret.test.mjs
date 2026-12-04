// `host().secret(id)` over a stand-in reach: the host's answer decides which ids exist, and a refusal is the same as an absence.
import assert from 'node:assert/strict';
import test from 'node:test';

import { Gone, NotFound } from 'guatiao';

import { SecretUnavailableError, UnknownSecretError, forgetHosts, host, readSecret } from '../src/index.js';
import { bound } from '../src/reach.js';
import { useHost } from '../src/services.js';

const VALUE = 'kx4-not-a-real-secret-77ab';

/** A reach that gives `own` and refuses every other id as the host does, or says the store is locked for `shut`. */
function reachFor(log) {
  return {
    scope: () => ({ kind: 'account', name: 'work', place: 'here', route: "the account's route" }),
    places: () => [{ name: 'here', title: 'here', os: 'linux', arch: 'x86_64', paths: 'posix', local: true, state: 'ready' }],
    secret(id) {
      log.push(id);
      if (id === 'own') return VALUE;
      if (id === 'shut') throw new Gone('locked: the store is locked');
      if (id === 'down') throw new Gone('unavailable: the keyring did not answer');
      throw new NotFound(`not_found: no secret ${id}`);
    },
  };
}

test.afterEach(() => {
  forgetHosts();
  useHost(undefined);
});

test('the value the host gives is a string, through host().secret and readSecret', () => {
  const log = [];
  bound(reachFor(log), () => {
    assert.equal(host().secret('own'), VALUE);
    assert.equal(readSecret('own'), VALUE);
  });
  assert.deepEqual(log, ['own', 'own']);
});

test('a secret the host will not give is the same refusal as one the store does not hold', () => {
  bound(reachFor([]), () => {
    const said = ['someone-elses', 'ghost'].map((id) => {
      try {
        host().secret(id);
      } catch (error) {
        assert.ok(error instanceof UnknownSecretError, String(error));
        assert.ok(!error.message.includes(VALUE));
        return error.message.replace(id, 'ID');
      }
      throw new Error(`${id} was given`);
    });
    assert.equal(said[0], said[1]);
    assert.match(said[0], /no secret ID/);
  });
});

test('a store that is locked or did not answer is told apart from a refusal', () => {
  bound(reachFor([]), () => {
    assert.throws(() => host().secret('shut'), (error) => error instanceof SecretUnavailableError && error.locked === true);
    assert.throws(() => host().secret('down'), (error) => error instanceof SecretUnavailableError && error.locked === false);
  });
});

test('secret works only while the host is calling a slot', () => {
  assert.throws(() => host().secret('own'), /no host call in progress/);
});
