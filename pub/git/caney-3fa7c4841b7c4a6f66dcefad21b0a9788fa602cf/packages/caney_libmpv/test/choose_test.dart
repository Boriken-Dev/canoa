import 'dart:io';

import 'package:caney_libmpv/src/libmpv.dart';
import 'package:caney_libmpv/src/windows_build.dart';
import 'package:flutter_test/flutter_test.dart';

/// The files a folder of libmpv holds for [processor], written under [root].
void fill(
  Directory root,
  Processor processor, {
  String dll = 'dll',
  String? without,
}) {
  final of = 'windows-${processor.recipeName}';
  for (final name in [
    '$of/libmpv-2.dll',
    '$of/libmpv.dll.a',
    '$of/include/mpv/client.h',
    '$of/include/mpv/render.h',
    '$of/include/mpv/render_gl.h',
    'licenses/mpv/Copyright',
    'notices/mpv.txt',
    'LIBRARIES.md',
  ]) {
    if (name.endsWith(without ?? '\u0000')) continue;
    File('${root.path}/$name')
      ..createSync(recursive: true)
      ..writeAsStringSync(dll);
  }
}

void main() {
  late Directory temp;
  late Directory cache;
  late List<String> said;
  late int builds;

  setUp(() {
    temp = Directory.systemTemp.createTempSync('caney_libmpv_test');
    cache = Directory('${temp.path}/cache/0123');
    said = [];
    builds = 0;
  });
  tearDown(() => temp.deleteSync(recursive: true));

  Future<LibmpvFolder> choose({
    Directory? named,
    Processor processor = Processor.arm64,
    Future<Directory> Function(Directory work)? build,
  }) => chooseLibmpv(
    processor: processor,
    named: named,
    cache: cache,
    say: said.add,
    build: (work) {
      builds++;
      if (build != null) return build(work);
      final out = Directory('${work.path}/out');
      fill(out, processor, dll: 'built');
      return Future.value(out);
    },
  );

  List<String> under(Directory folder) => folder.existsSync()
      ? [
          for (final each in folder.listSync())
            each.uri.pathSegments.reversed.elementAt(each is Directory ? 1 : 0),
        ]
      : [];

  test('a named folder is taken as it is', () async {
    final named = Directory('${temp.path}/own');
    fill(named, Processor.arm64, dll: 'own');
    final chosen = await choose(named: named);
    expect(chosen.library.readAsStringSync(), 'own');
    expect(builds, 0);
    expect(cache.existsSync(), isFalse);
  });

  test('a named folder needs no cache; without one the rest stops', () async {
    // Where LOCALAPPDATA is not set, as on Linux, there is no cache.
    Future<LibmpvFolder> without(Directory? named) => chooseLibmpv(
      processor: Processor.arm64,
      named: named,
      cache: null,
      say: said.add,
      build: (work) => fail('nothing is built without a cache'),
    );
    final named = Directory('${temp.path}/own');
    fill(named, Processor.arm64, dll: 'own');
    expect((await without(named)).library.readAsStringSync(), 'own');
    await expectLater(
      without(null),
      throwsA(
        isA<CannotBuild>().having(
          (e) => e.message,
          'message',
          contains('LOCALAPPDATA'),
        ),
      ),
    );
  });

  test(
    'a named folder that lacks a file stops, and nothing is built',
    () async {
      final named = Directory('${temp.path}/own');
      fill(named, Processor.arm64, without: 'libmpv.dll.a');
      await expectLater(
        choose(named: named),
        throwsA(
          isA<CannotBuild>().having(
            (e) => e.message,
            'message',
            allOf(contains('windows-aarch64/libmpv.dll.a'), contains('folder')),
          ),
        ),
      );
      expect(builds, 0);
    },
  );

  test('a named folder without this processor stops', () async {
    final named = Directory('${temp.path}/own');
    fill(named, Processor.x64);
    await expectLater(choose(named: named), throwsA(isA<CannotBuild>()));
  });

  test('the cache is taken without a build or a word', () async {
    fill(Directory('${cache.path}/aarch64'), Processor.arm64, dll: 'kept');
    final chosen = await choose();
    expect(chosen.library.readAsStringSync(), 'kept');
    expect(builds, 0);
    expect(said, isEmpty);
  });

  test('else it builds beside the cache, says so once, and keeps it', () async {
    late Directory workedIn;
    final chosen = await choose(
      build: (work) async {
        workedIn = work;
        expect(Directory('${cache.path}/aarch64').existsSync(), isFalse);
        final out = Directory('${work.path}/out');
        fill(out, Processor.arm64, dll: 'built');
        return out;
      },
    );
    expect(chosen.library.readAsStringSync(), 'built');
    expect(chosen.root.path, Directory('${cache.path}/aarch64').path);
    expect(workedIn.parent.path, cache.path);
    expect(workedIn.existsSync(), isFalse);
    expect(under(cache), ['aarch64']);
    expect(said, hasLength(1));
    expect(said.single, allOf(contains('building'), contains('minutes')));

    await choose();
    expect(builds, 1);
  });

  test('what was built is older than the build that asked for it', () async {
    final asked = DateTime.now();
    final built = await choose();
    for (final file in built.files) {
      expect(file.lastModifiedSync().isBefore(asked), isTrue);
    }
  });

  test('a build that fails leaves nothing behind', () async {
    await expectLater(
      choose(
        build: (work) async {
          fill(Directory('${work.path}/out'), Processor.arm64);
          throw CannotBuild('it broke');
        },
      ),
      throwsA(isA<CannotBuild>()),
    );
    expect(under(cache), isEmpty);
  });

  test('a build that leaves a file out is not kept', () async {
    await expectLater(
      choose(
        build: (work) async {
          final out = Directory('${work.path}/out');
          fill(out, Processor.arm64, without: 'libmpv-2.dll');
          return out;
        },
      ),
      throwsA(isA<CannotBuild>()),
    );
    expect(under(cache), isEmpty);
  });

  test('a build that another finished first takes theirs', () async {
    final chosen = await choose(
      build: (work) async {
        fill(Directory('${cache.path}/aarch64'), Processor.arm64, dll: 'first');
        final out = Directory('${work.path}/out');
        fill(out, Processor.arm64, dll: 'second');
        return out;
      },
    );
    expect(chosen.library.readAsStringSync(), 'first');
    expect(under(cache), ['aarch64']);
  });

  test('a kept folder that has lost a file is built again', () async {
    fill(
      Directory('${cache.path}/aarch64'),
      Processor.arm64,
      without: 'libmpv-2.dll',
    );
    final chosen = await choose();
    expect(chosen.library.readAsStringSync(), 'built');
    expect(under(cache), ['aarch64']);
  });

  test(
    'a build takes away what an interrupted one left, when it is old',
    () async {
      File left(String name, Duration ago) =>
          File('${cache.path}/w$name/started')
            ..createSync(recursive: true)
            ..setLastModifiedSync(DateTime.now().subtract(ago));
      final old = left('1', const Duration(days: 2));
      final running = left('2', const Duration(hours: 1));
      await choose();
      expect(old.parent.existsSync(), isFalse);
      expect(running.existsSync(), isTrue);
    },
  );

  test('two builds at once both get a whole folder', () async {
    final both = await Future.wait([choose(), choose()]);
    for (final each in both) {
      expect(each.missing(), isEmpty);
    }
    expect(under(cache), ['aarch64']);
  });

  test('the recipe is named by its files, wherever it lies', () {
    Directory recipe(String at, String pins) {
      final folder = Directory('${temp.path}/$at');
      for (final (name, text) in [('pins', pins), ('patches/a.patch', 'p')]) {
        File('${folder.path}/$name')
          ..createSync(recursive: true)
          ..writeAsStringSync(text);
      }
      return folder;
    }

    final one = recipeHash(recipe('one', 'mpv 1'));
    expect(one, matches(RegExp(r'^[0-9a-f]{12}$')));
    expect(recipeHash(recipe('two', 'mpv 1')), one);
    expect(recipeHash(recipe('three', 'mpv 2')), isNot(one));
  });

  test('a folder named with a slash at its end is the same folder', () {
    final recipe = Directory('${temp.path}/recipe');
    File('${recipe.path}/pins')
      ..createSync(recursive: true)
      ..writeAsStringSync('mpv 1');
    for (final end in ['/', Platform.pathSeparator]) {
      expect(recipeHash(Directory('${recipe.path}$end')), recipeHash(recipe));
      expect(
        LibmpvFolder(
          Directory('${temp.path}/none$end'),
          Processor.x64,
        ).missing(),
        contains('windows-x86_64/libmpv-2.dll'),
      );
    }
  });

  test('a path too long or too odd for the tools is not built in', () {
    expect(
      fitsTheTools(r'D:\Homes\ana\AppData\Local\caney\libmpv\0123\w1'),
      isTrue,
    );
    expect(fitsTheTools(r'D:\Homes\Ana Luz\AppData\Local\caney'), isFalse);
    expect(fitsTheTools(r'D:\Homes\José\AppData\Local\caney'), isFalse);
    expect(fitsTheTools('C:/${'a' * 100}'), isFalse);
  });

  test('the tools are for the computer, not for the Dart that asks', () async {
    for (final (says, processor) in [
      ('ARM64', Processor.arm64),
      ('AMD64', Processor.x64),
    ]) {
      expect(
        await computerProcessor(
          environment: {'SystemRoot': r'C:\Windows'},
          run: (program, arguments) async => ProcessResult(
            0,
            0,
            '    PROCESSOR_ARCHITECTURE    REG_SZ    $says\r\n',
            '',
          ),
        ),
        processor,
      );
    }
  });

  test('a computer with no curl and tar is told what gets them', () async {
    await expectLater(
      buildOnWindows(
        work: temp,
        recipe: temp,
        downloads: temp,
        log: File('${temp.path}/log'),
        processor: Processor.arm64,
        host: Processor.arm64,
        jobs: 1,
        environment: {'SystemRoot': temp.path},
      ),
      throwsA(
        isA<CannotBuild>().having(
          (e) => e.message,
          'message',
          allOf(contains('curl.exe'), contains('Windows Update')),
        ),
      ),
    );
  });

  test('a recipe file under another name is another recipe', () {
    Directory recipe(String at, String name) {
      final folder = Directory('${temp.path}/$at');
      File('${folder.path}/$name')
        ..createSync(recursive: true)
        ..writeAsStringSync('same');
      return folder;
    }

    expect(
      recipeHash(recipe('one', 'a.patch')),
      isNot(recipeHash(recipe('two', 'b.patch'))),
    );
  });

  test('a page of the recipe is no part of its name', () {
    final folder = Directory('${temp.path}/recipe')..createSync();
    File('${folder.path}/pins').writeAsStringSync('mpv 1');
    final before = recipeHash(folder);
    File('${folder.path}/README.md').writeAsStringSync('words');
    expect(recipeHash(folder), before);
  });

  test('the texts to hand on are staged in one folder', () {
    final from = Directory('${temp.path}/from');
    fill(from, Processor.x64);
    final to = Directory('${temp.path}/to/notices');
    File('${to.path}/gone.txt').createSync(recursive: true);
    stageNotices(LibmpvFolder(from, Processor.x64), to);
    expect(to.listSync().map((e) => e.uri.pathSegments.last), ['mpv.txt']);
  });

  test('a folder with no texts stages none', () {
    final to = Directory('${temp.path}/to/notices');
    stageNotices(LibmpvFolder(temp, Processor.x64), to);
    expect(to.existsSync(), isFalse);
  });

  test('what media_kit_video links with is laid out as it looks for it', () {
    final from = Directory('${temp.path}/from');
    fill(from, Processor.x64);
    final to = Directory('${temp.path}/to');
    File('${to.path}/include/old.h').createSync(recursive: true);
    stage(LibmpvFolder(from, Processor.x64), to);
    expect(File('${to.path}/libmpv.dll.a').existsSync(), isTrue);
    for (final header in ['client.h', 'render.h', 'render_gl.h']) {
      expect(File('${to.path}/include/$header').existsSync(), isTrue);
    }
    expect(File('${to.path}/include/old.h').existsSync(), isFalse);
  });
}
