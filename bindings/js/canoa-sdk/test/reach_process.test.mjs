// `host().run`, `spawn`, the errors by their words, and the base class that lends a slot the reach, over the stand-in reach.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { BadValue, Busy, Gone, NotFound, Unsupported } from 'guatiao';

import {
  BlockingIOError,
  CalledProcessError,
  CatalogGenerator,
  ConnectionError,
  FileExistsError,
  FileNotFoundError,
  IsADirectoryError,
  NotADirectoryError,
  NotImplementedError,
  OSError,
  PermissionError,
  TimeoutError,
  TimeoutExpired,
  TlsError,
  ValueError,
  bound,
  current,
  env,
  host,
  scope,
  translate,
} from '../src/index.js';
import { FLAVOURS, where, withFake } from './support/helpers.mjs';

const node = (/** @type {string[]} */ ...args) => [process.execPath, ...args];

test('a slot that does not name the reach still sees it for the call, and the author never gets it as an argument', () => {
  /** @type {unknown[][]} */
  const seen = [];
  class Mine extends CatalogGenerator {
    static generator = 'mine';
    static title = 'Mine';
    generate(request, spawner, content) {
      seen.push([request, spawner, content, current() !== undefined, arguments.length, scope().place]);
      return 'text';
    }
  }
  withFake({ places: { here: 'posix' } }, (fake) => {
    assert.equal(new Mine().generate('r', 's', 'c', /** @type {any} */ (fake)), 'text');
    assert.deepEqual(seen, [['r', 's', 'c', true, 3, 'here']]);
  });
  assert.equal(current(), undefined, 'the reach is gone when the slot returns');
});

test('a slot that names the reach is handed it too, and a failing slot lets it go', () => {
  /** @type {unknown[]} */
  const given = [];
  class Names extends CatalogGenerator {
    static generator = 'names';
    static title = 'Names';
    generate(_request, _spawner, _content, reach) {
      given.push(reach);
      throw new Error('refused');
    }
  }
  withFake({ places: { here: 'posix' } }, (fake) => {
    assert.throws(() => new Names().generate('r', 's', 'c', /** @type {any} */ (fake)), /refused/);
    assert.equal(given[0], fake);
  });
  assert.equal(current(), undefined);
});

test('a call made with no reach in it is the author\'s own call and sees none', () => {
  class Plain extends CatalogGenerator {
    static generator = 'plain';
    static title = 'Plain';
    generate() {
      return String(current());
    }
  }
  assert.equal(new Plain().generate('r', 's', 'c'), 'undefined');
});

test('a host made in a call raises when used outside one, and host() and env() say so', () => {
  const kept = withFake({ places: { here: 'posix' } }, () => ({ h: host(), p: host().path('/x') }));
  assert.throws(() => kept.h.run(['x']), /no host call in progress/);
  assert.throws(() => kept.p.exists(), /no host call in progress/);
  assert.throws(() => host(), /no host call in progress/);
  assert.throws(() => env('x'), /no host call in progress/);
});

test('run answers a completed process, and a command written as a string is a script of the place\'s shell', () => {
  withFake({ places: { here: 'posix' } }, (fake) => {
    const done = host().run(node('-e', "console.log('out line'); console.error('err line')"));
    assert.equal(done.returncode, 0);
    assert.equal(new TextDecoder().decode(/** @type {Uint8Array} */ (done.stdout)).trim(), 'out line');
    assert.equal(host().run(node('-e', "console.log('héllo')"), { text: true }).stdout, 'héllo\n');
    assert.equal(host().run(node('-e', "console.error('oops')"), { encoding: 'utf-8' }).stderr, 'oops\n');
    host().run("console.log('script')");
    assert.equal(fake.log().calls.filter((c) => c === 'spawn').length, 4);
  });
});

test('run raises on a failing status and returns it without check', () => {
  withFake({ places: { here: 'posix' } }, () => {
    assert.throws(
      () => host().run(node('-e', "console.log('before'); process.exit(3)"), { text: true }),
      (e) => e instanceof CalledProcessError && e.returncode === 3 && e.stdout === 'before\n',
    );
    assert.equal(host().run(node('-e', 'process.exit(3)'), { check: false }).returncode, 3);
    assert.equal(host().run(node('-e', 'process.exit(0)'), { captureOutput: false }).stdout, null);
  });
});

test('run takes input, a working folder and environment changes', () => {
  withFake({ places: { here: 'posix' } }, () => {
    host().path('/work').mkdir({ parents: true });
    const program = "let s='';process.stdin.on('data',d=>s+=d).on('end',()=>console.log(JSON.stringify([s,process.cwd().endsWith('work'),process.env.KEPT,process.env.REMOVED ?? null])))";
    process.env.REMOVED = 'present';
    const done = host().run(node('-e', program), { input: 'typed', cwd: '/work', env: { KEPT: 'yes', REMOVED: null }, text: true });
    delete process.env.REMOVED;
    assert.deepEqual(JSON.parse(/** @type {string} */ (done.stdout)), ['typed', true, 'yes', null]);
  });
});

test('run gives up on a program past its timeout, and the program is killed', () => {
  withFake({ places: { here: 'posix' } }, (fake) => {
    const started = Date.now();
    assert.throws(
      () => host().run(node('-e', "console.log('begun'); setTimeout(() => {}, 60000)"), { timeout: 0.5, text: true }),
      (e) => e instanceof TimeoutExpired && e.timeout === 0.5 && String(e.stdout).startsWith('begun'),
    );
    assert.ok(Date.now() - started < 10_000);
    assert.equal(fake.running(), 0);
  });
});

for (const paths of FLAVOURS) {
  test(`run in the other place asks that place (${paths})`, () => {
    withFake({ places: { here: paths, box: paths }, default: 'box' }, (fake) => {
      env('box').path(where(paths, 'marker')).writeText('x');
      assert.equal(env().run(node('-e', "console.log('in box')"), { text: true }).stdout, 'in box\n');
      void fake;
    });
  });
}

test('spawn is a persistent process that reads and writes', () => {
  withFake({ places: { here: 'posix' } }, () => {
    const program = "process.stdin.on('data', d => process.stdout.write('echo:' + d)).on('end', () => process.exit(7))";
    const process_ = host().spawn(node('-e', program), { encoding: 'utf-8' });
    process_.write('one\n');
    assert.equal(process_.read(5), 'echo:');
    assert.equal(process_.read(4), 'one\n');
    assert.equal(process_.returncode, null);
    process_.sendEof();
    assert.equal(process_.wait(10), 7);
    assert.equal(process_.read(), '');
    assert.equal(process_.returncode, 7);
    process_.close();
    assert.throws(() => process_.write('x'), ValueError);
  });
});

test('spawn without an encoding reads bytes, and a running one is killed on close', () => {
  withFake({ places: { here: 'posix' } }, (fake) => {
    const running = host().spawn(node('-e', "process.stdout.write('ready'); setTimeout(() => {}, 60000)"));
    const bytes = running.read(5);
    assert.ok(bytes instanceof Uint8Array);
    assert.equal(new TextDecoder().decode(bytes), 'ready');
    assert.throws(() => running.wait(0.2), TimeoutExpired);
    running.terminate();
    running.close();
    assert.equal(fake.running(), 0);
    const ended = host().spawn(node('-e', "console.error('only error')"), { encoding: 'utf-8' });
    assert.equal(ended.readStderr(), 'only error\n');
    ended.close();
  });
});

test('text reads never cut a character', () => {
  withFake({ places: { here: 'posix' } }, () => {
    const s = host().spawn(node('-e', "process.stdout.write('é€😀')"), { encoding: 'utf-8' });
    assert.equal(s.read(1), 'é');
    assert.equal(s.read(1), '€');
    assert.equal(s.read(1), '😀');
    assert.equal(s.read(1), '');
    s.close();
  });
});

test('a terminal is what the place offers, and needs a program rather than a script', () => {
  withFake({ places: { here: 'posix' } }, () => {
    assert.throws(() => host().spawn(node('-e', ''), { terminal: true }), (e) => e instanceof NotImplementedError && /no terminal/.test(e.message));
    assert.throws(() => host().spawn('echo hi', { terminal: true }), (e) => e instanceof NotImplementedError && /a program, not a script/.test(e.message));
  });
});

for (const [word, expected, code] of /** @type {[string, Function, string][]} */ ([
  ['not_found', FileNotFoundError, 'ENOENT'],
  ['denied', PermissionError, 'EACCES'],
  ['outside_root', PermissionError, 'EACCES'],
  ['exists', FileExistsError, 'EEXIST'],
  ['not_a_directory', NotADirectoryError, 'ENOTDIR'],
  ['is_a_directory', IsADirectoryError, 'EISDIR'],
  ['not_empty', OSError, 'ENOTEMPTY'],
  ['invalid', OSError, 'EINVAL'],
  ['io', OSError, 'EIO'],
  ['crosses_devices', OSError, 'EXDEV'],
  ['too_large', OSError, 'EFBIG'],
  ['timeout', TimeoutError, 'ETIMEDOUT'],
  ['connect', ConnectionError, 'ECONNREFUSED'],
  ['proxy', ConnectionError, 'ECONNREFUSED'],
  ['route', ConnectionError, 'ECONNREFUSED'],
  ['tls', TlsError, 'ETLS'],
  ['unsupported', NotImplementedError, undefined],
])) {
  test(`the host's word ${word} is ${expected.name}`, () => {
    const error = /** @type {any} */ (translate(new BadValue(`${word}: the words after`)));
    assert.ok(error instanceof expected, String(error));
    assert.equal(error.message, 'the words after');
    if (code) assert.equal(error.code, code);
  });
}

test('a failure with no word is the error its status stands for', () => {
  assert.ok(translate(new Unsupported('unsupported: no files')) instanceof NotImplementedError);
  assert.ok(translate(new Gone('handle gone')) instanceof ConnectionError);
  assert.ok(translate(new NotFound('something')) instanceof FileNotFoundError);
  assert.ok(translate(new BadValue('nonsense')) instanceof ValueError);
  assert.ok(translate(new Busy('later')) instanceof BlockingIOError);
  const own = new TypeError('mine');
  assert.equal(translate(own), own);
});

test('bound makes a reach current for a block, and takes it away', () => {
  withFake({ places: { here: 'posix' } }, (fake) => {
    assert.equal(current(), fake);
    bound(/** @type {any} */ ({ ...fake, marker: 1 }), () => assert.equal(/** @type {any} */ (current()).marker, 1));
    assert.equal(current(), fake);
  });
});
