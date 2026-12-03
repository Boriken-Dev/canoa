// What the reach tests share: a fake reach made and closed around a body, and absolute paths of either flavour.
import assert from 'node:assert/strict';

import { bound, forgetHosts } from '../../src/index.js';
import { FakeReach } from './fake_reach.mjs';

/**
 * Runs `body` with a stand-in reach as the current one, then checks no program it started still runs and ends the fake.
 * @param {{ places?: Record<string, 'posix' | 'windows'>, default?: string } | undefined} options
 * @param {(fake: FakeReach) => unknown} body
 */
export function withFake(options, body) {
  forgetHosts();
  const fake = new FakeReach(options);
  try {
    return bound(/** @type {any} */ (fake), () => body(fake));
  } finally {
    try {
      assert.equal(fake.running(), 0, 'a program the test started still runs');
    } finally {
      fake.close();
      forgetHosts();
    }
  }
}

/** The two flavours of path every file test runs in. */
export const FLAVOURS = /** @type {const} */ (['posix', 'windows']);

/**
 * An absolute path of the flavour, the way a provider would write one.
 * @param {'posix' | 'windows'} paths
 * @param {...string} names
 */
export function where(paths, ...names) {
  return paths === 'windows' ? `C:\\${names.join('\\')}` : `/${names.join('/')}`;
}
