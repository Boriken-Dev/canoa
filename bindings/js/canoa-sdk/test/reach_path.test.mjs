// `Path`: names in either flavour, and what a path does in its place, over the stand-in reach (test/support/fake_reach.mjs).
import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { test } from 'node:test';

import {
  FileExistsError,
  FileNotFoundError,
  IsADirectoryError,
  NotADirectoryError,
  OSError,
  Path,
  UnknownPlaceError,
  ValueError,
  env,
  host,
  places,
  scope,
} from '../src/index.js';
import { FLAVOURS, where, withFake } from './support/helpers.mjs';

test('a posix path has the names pathlib gives it', () => {
  const p = new Path('here', 'posix', '/srv', 'app/', './lib', 'util.tar.gz');
  assert.equal(p.toString(), '/srv/app/lib/util.tar.gz');
  assert.deepEqual(p.parts, ['/', 'srv', 'app', 'lib', 'util.tar.gz']);
  assert.equal(p.name, 'util.tar.gz');
  assert.equal(p.stem, 'util.tar');
  assert.equal(p.suffix, '.gz');
  assert.deepEqual(p.suffixes, ['.tar', '.gz']);
  assert.equal(p.parent.toString(), '/srv/app/lib');
  assert.deepEqual(p.parents.map(String), ['/srv/app/lib', '/srv/app', '/srv', '/']);
  assert.equal(p.isAbsolute(), true);
  assert.equal(new Path('here', 'posix', 'a', 'b').isAbsolute(), false);
  assert.equal(new Path('here', 'posix', '/a', '/b').toString(), '/b');
  assert.equal(new Path('here', 'posix').toString(), '.');
  assert.equal(new Path('here', 'posix', '.hidden').suffix, '');
  assert.equal(p.withName('x.txt').toString(), '/srv/app/lib/x.txt');
  assert.equal(p.withSuffix('.zip').toString(), '/srv/app/lib/util.tar.zip');
  assert.equal(p.withStem('pkg').toString(), '/srv/app/lib/pkg.gz');
  assert.equal(p.relativeTo('/srv').toString(), 'app/lib/util.tar.gz');
  assert.equal(p.isRelativeTo('/etc'), false);
  assert.throws(() => p.relativeTo('/etc'), ValueError);
  assert.throws(() => p.withName('a/b'), ValueError);
  assert.equal(p.joinpath('..', 'x').toString(), '/srv/app/lib/util.tar.gz/../x');
  assert.equal(p.joinpath('..', 'x').resolve().toString().endsWith('/srv/app/lib/x'), true);
});

test('a windows path has a drive, a root and case-insensitive names', () => {
  const p = new Path('here', 'windows', 'C:/Store', 'me\\docs', 'a.TXT');
  assert.equal(p.toString(), 'C:\\Store\\me\\docs\\a.TXT');
  assert.deepEqual(p.parts, ['C:\\', 'Store', 'me', 'docs', 'a.TXT']);
  assert.equal(p.drive, 'C:');
  assert.equal(p.root, '\\');
  assert.equal(p.anchor, 'C:\\');
  assert.equal(p.suffix, '.TXT');
  assert.equal(p.isAbsolute(), true);
  assert.equal(new Path('here', 'windows', '\\x').isAbsolute(), false);
  assert.equal(new Path('here', 'windows', 'C:\\a', 'D:\\b').toString(), 'D:\\b');
  assert.equal(new Path('here', 'windows', 'C:\\a', '\\b').toString(), 'C:\\b');
  assert.equal(new Path('here', 'windows', '\\\\server\\share\\x').drive, '\\\\server\\share');
  assert.equal(p.relativeTo('c:\\store').toString(), 'me\\docs\\a.TXT');
  assert.equal(p.equals(new Path('here', 'windows', 'c:\\STORE\\me\\docs\\a.txt')), true);
  assert.equal(p.equals(new Path('elsewhere', 'windows', 'C:\\Store\\me\\docs\\a.TXT')), false);
  assert.equal(p.parent.parent.toString(), 'C:\\Store\\me');
  assert.equal(p.withName('b.md').toString(), 'C:\\Store\\me\\docs\\b.md');
});

for (const paths of FLAVOURS) {
  test(`a ${paths} path writes, reads, lists and removes in its place`, () => {
    withFake({ places: { here: paths, box: paths }, default: 'box' }, (fake) => {
      const folder = host().path(where(paths, 'work', 'notes'));
      folder.mkdir({ parents: true });
      assert.equal(folder.isDir(), true);
      const note = folder.joinpath('a.txt');
      assert.equal(note.exists(), false);
      assert.equal(note.writeText('héllo'), 6);
      assert.equal(note.readText(), 'héllo');
      assert.deepEqual([...note.readBytes()], [...new TextEncoder().encode('héllo')]);
      assert.equal(note.stat().size, 6);
      assert.equal(note.isFile(), true);
      assert.equal(note.stat().isFile(), true);
      folder.joinpath('b.bin').writeBytes(new Uint8Array([1, 2, 3]));
      assert.deepEqual(folder.iterdir().map((p) => p.name), ['a.txt', 'b.bin']);
      assert.deepEqual(folder.glob('*.txt').map((p) => p.name), ['a.txt']);
      const moved = note.rename(folder.joinpath('c.txt'));
      assert.equal(moved.name, 'c.txt');
      assert.equal(note.exists(), false);
      assert.equal(moved.readText(), 'héllo');
      moved.unlink();
      assert.throws(() => moved.unlink(), FileNotFoundError);
      moved.unlink({ missingOk: true });
      assert.throws(() => folder.unlink(), IsADirectoryError);
      assert.throws(() => folder.joinpath('b.bin').rmdir(), NotADirectoryError);
      assert.throws(() => folder.rmdir(), (error) => error instanceof OSError && error.code === 'ENOTEMPTY');
      folder.parent.rm({ recursive: true });
      assert.equal(folder.exists(), false);
      // The files really are in the place's folder of the stand-in.
      assert.deepEqual(fake.log().calls.filter((c) => c === 'spawn'), []);
    });
  });

  test(`a ${paths} path is in the place it names, and the scope's default is env()`, () => {
    withFake({ places: { here: paths, box: paths }, default: 'box' }, () => {
      host().path(where(paths, 'x.txt')).writeText('on here');
      assert.equal(env('box').path(where(paths, 'x.txt')).exists(), false);
      assert.equal(env().path(where(paths, 'x.txt')).exists(), false);
      env().path(where(paths, 'x.txt')).writeText('on box');
      assert.equal(env('box').path(where(paths, 'x.txt')).readText(), 'on box');
      assert.equal(host().path(where(paths, 'x.txt')).readText(), 'on here');
      assert.equal(env().name, 'box');
      assert.equal(host().name, 'here');
      assert.throws(() => host().path(where(paths, 'x.txt')).rename(env('box').path(where(paths, 'y.txt'))), (e) => e instanceof OSError && e.code === 'EXDEV');
      const copy = host().path(where(paths, 'x.txt')).copy(env('box').path(where(paths, 'z.txt')));
      assert.equal(copy.readText(), 'on here');
    });
  });

  test(`a ${paths} file opens for positioned reads, writes and appends`, () => {
    withFake({ places: { here: paths } }, () => {
      const file = host().path(where(paths, 'data.bin'));
      const out = file.open('wb');
      assert.equal(out.write(new Uint8Array([104, 101, 108, 108, 111])), 5);
      out.close();
      assert.throws(() => out.write(new Uint8Array(1)), ValueError);
      const again = file.open('r+b');
      assert.equal(again.seek(1), 1);
      assert.equal(again.write(new Uint8Array([69])), 1);
      assert.equal(again.seek(0), 0);
      assert.equal(new TextDecoder().decode(/** @type {Uint8Array} */ (again.read())), 'hEllo');
      assert.equal(again.seek(-2, 2), 3);
      assert.equal(new TextDecoder().decode(/** @type {Uint8Array} */ (again.read(1))), 'l');
      again.truncate(2);
      again.close();
      assert.equal(file.readText(), 'hE');
      const appended = file.open('a');
      appended.write('!!');
      appended.close();
      assert.equal(file.readText(), 'hE!!');
      assert.throws(() => file.open('rz'), ValueError);
      assert.throws(() => file.open('x'), FileExistsError);
      const text = file.open('r');
      assert.equal(text.read(), 'hE!!');
      text.close();
      assert.throws(() => file.open('r').write('no'), (e) => e instanceof OSError && e.code === 'EBADF');
    });
  });

  test(`a failure is the error JavaScript's callers know for it (${paths})`, () => {
    withFake({ places: { here: paths } }, () => {
      const missing = host().path(where(paths, 'nothing', 'here'));
      assert.throws(() => missing.stat(), (e) => e instanceof FileNotFoundError && e.code === 'ENOENT' && e.errno === 2);
      assert.throws(() => missing.readText(), FileNotFoundError);
      assert.equal(missing.exists(), false);
      assert.equal(missing.isDir(), false);
      assert.throws(() => host().path(where(paths, 'a')).mkdir() || host().path(where(paths, 'a')).mkdir(), FileExistsError);
      host().path(where(paths, 'a')).mkdir({ existOk: true });
      assert.throws(() => host().path(where(paths, 'p', 'q')).mkdir(), FileNotFoundError);
    });
  });

  test(`a listing longer than a page is read page by page (${paths})`, () => {
    withFake({ places: { here: paths } }, (fake) => {
      const folder = path.join(fake.root, 'here', 'many');
      mkdirSync(folder);
      for (let i = 0; i < 2100; i += 1) writeFileSync(path.join(folder, `f${String(i).padStart(4, '0')}`), '');
      const names = host().path(where(paths, 'many')).iterdir().map((p) => p.name);
      assert.equal(names.length, 2100);
      assert.equal(names[0], 'f0000');
      assert.equal(names[2099], 'f2099');
    });
  });

  test(`glob and walk go through the folders (${paths})`, () => {
    withFake({ places: { here: paths } }, () => {
      const root = host().path(where(paths, 'tree'));
      root.joinpath('a', 'b').mkdir({ parents: true });
      root.joinpath('a', 'one.txt').writeText('1');
      root.joinpath('a', 'b', 'two.txt').writeText('2');
      root.joinpath('top.md').writeText('3');
      assert.deepEqual(root.glob('**/*.txt').map((p) => p.relativeTo(root).toString().replace(/\\/g, '/')), ['a/b/two.txt', 'a/one.txt']);
      assert.deepEqual(root.glob('a/*.txt').map((p) => p.name), ['one.txt']);
      assert.deepEqual(root.glob('*').map((p) => p.name), ['a', 'top.md']);
      assert.deepEqual(root.glob('?op.md').map((p) => p.name), ['top.md']);
      const walked = root.walk().map(([dir, dirs, files]) => [dir.relativeTo(root).toString().replace(/\\/g, '/').replace(/^\.$/, ''), dirs, files]);
      assert.deepEqual(walked, [['', ['a'], ['top.md']], ['a', ['b'], ['one.txt']], ['a/b', [], ['two.txt']]]);
      assert.equal(root.copy(host().path(where(paths, 'tree2'))).joinpath('a', 'b', 'two.txt').readText(), '2');
    });
  });

  test(`a relative path is taken from the place's folder, and touch and utime set the times (${paths})`, () => {
    withFake({ places: { here: paths } }, () => {
      const cwd = host().path(paths === 'windows' ? 'C:\\work' : '/work');
      cwd.mkdir({ parents: true });
      const relative = host().path('rel.txt');
      assert.equal(relative.isAbsolute(), false);
      relative.writeText('there');
      assert.equal(cwd.joinpath('rel.txt').readText(), 'there');
      assert.equal(relative.absolute().toString(), cwd.joinpath('rel.txt').toString());
      relative.utime({ atime: 1_000_000, mtime: 2_000_000 });
      assert.equal(relative.stat().mtimeMs, 2_000_000);
      const fresh = cwd.joinpath('made');
      fresh.touch();
      assert.equal(fresh.stat().size, 0);
      assert.throws(() => fresh.touch({ existOk: false }), FileExistsError);
    });
  });
}

test('a symbolic link is made and read', (t) => {
  withFake({ places: { here: 'posix' } }, (fake) => {
    const link = host().path('/link');
    try {
      link.symlinkTo('/target.txt');
    } catch (error) {
      if (error instanceof OSError) return t.skip('this machine does not let the test make links');
      throw error;
    }
    assert.equal(link.isSymlink(), true);
    assert.ok(link.readlink().toString().endsWith('target.txt'));
    assert.equal(link.lstat().isSymlink(), true);
    void fake;
  });
});

test('a place the host does not have is refused by name, and places and scope say what the reach says', () => {
  withFake({ places: { here: 'posix', box: 'windows' }, default: 'box' }, () => {
    assert.throws(() => env('no-such-environment'), (e) => e instanceof UnknownPlaceError && /no environment no-such-environment/.test(e.message));
    assert.deepEqual(places().map((p) => [p.name, p.paths]), [['here', 'posix'], ['box', 'windows']]);
    assert.deepEqual(scope(), { kind: 'host', name: null, place: 'box', route: "the host's network" });
    assert.equal(env().path('C:\\x').paths, 'windows');
    assert.deepEqual(env().info(), { osFamily: 'windows', osName: 'windows', architecture: 'x86_64' });
    assert.deepEqual(host().info(), { osFamily: 'posix', osName: 'linux', architecture: 'x86_64' });
  });
});
