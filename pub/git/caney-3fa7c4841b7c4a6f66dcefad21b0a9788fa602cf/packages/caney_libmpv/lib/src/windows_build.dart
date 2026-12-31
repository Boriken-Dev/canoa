/// The recipe run on a Windows computer. It needs nothing installed: Windows' own curl and tar bring the pinned
/// llvm-mingw, which holds the compiler, a shell and make, and recipe/windows-host.sh does the rest.
library;

import 'dart:io';
import 'dart:math';

import 'package:crypto/crypto.dart';

import 'libmpv.dart';

/// Whether the build's tools can work in [path]: not all take a space or a letter outside ASCII, and most stop at
/// Windows' 260 characters of path, of which the sources take up to 160 below it.
bool fitsTheTools(String path) =>
    path.length <= 90 && RegExp(r'^[A-Za-z0-9_\-.:/\\~()+]+$').hasMatch(path);

String _system32(Map<String, String> env) =>
    '${env['SystemRoot'] ?? env['SYSTEMROOT']}\\System32';

/// The processor of this computer, which is not always that of the Dart that runs the hook: an x64 Dart on Arm64
/// Windows is emulated, as x64 tools would be, and their shell dies there.
Future<Processor> computerProcessor({
  Map<String, String>? environment,
  Future<ProcessResult> Function(String program, List<String> arguments) run =
      Process.run,
}) async {
  final env = environment ?? Platform.environment;
  // A process's own PROCESSOR_ARCHITECTURE says what it is emulated as; the system's says what the computer is.
  final result = await run('${_system32(env)}\\reg.exe', [
    'query',
    r'HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment',
    '/v',
    'PROCESSOR_ARCHITECTURE',
  ]);
  return '${result.stdout}'.contains('ARM64') ? Processor.arm64 : Processor.x64;
}

/// Builds libmpv for [processor] in [work] and answers with the folder of the result.
///
/// [host] is this computer's processor, whose tools are taken. [downloads] is kept between builds. The log of a build that
/// failed is left at [log].
Future<Directory> buildOnWindows({
  required Directory work,
  required Directory recipe,
  required Directory downloads,
  required File log,
  required Processor processor,
  required Processor host,
  required int jobs,
  Map<String, String>? environment,
}) async {
  final env = environment ?? Platform.environment;
  final system32 = _system32(env);
  final curl = '$system32\\curl.exe';
  final tar = '$system32\\tar.exe';
  if (!File(curl).existsSync() || !File(tar).existsSync()) {
    throw CannotBuild(
      'caney_libmpv: cannot build: this Windows has no curl.exe and tar.exe in $system32. Windows 10 1803 and later '
      'have both (Settings, Windows Update).',
    );
  }

  // Where the cache's path will not do, the build is at the drive's root.
  final beside = fitsTheTools(work.path);
  final at = beside
      ? work
      : (Directory(
          '${env['SystemDrive'] ?? env['SYSTEMDRIVE'] ?? 'C:'}\\clm${Random().nextInt(1 << 32).toRadixString(16)}',
        )..createSync());
  try {
    final here = at.path.replaceAll('\\', '/');
    File('$here/.caney-libmpv-work').writeAsStringSync('');
    for (final folder in ['llvm-mingw', 'tmp']) {
      Directory('$here/$folder').createSync();
    }
    downloads.createSync(recursive: true);

    final compiler = await _download(recipe, downloads, host, curl);
    await _run(tar, [
      '-xf',
      compiler.path,
      '-C',
      '$here/llvm-mingw',
      '--strip-components=1',
    ]);

    final tools = '$here/llvm-mingw';
    final process = await Process.start(
      '$tools/busybox/bin/sh.exe',
      ['${recipe.path.replaceAll('\\', '/')}/windows-host.sh'],
      workingDirectory: here,
      includeParentEnvironment: false,
      environment: {
        for (final MapEntry(:key, :value) in env.entries)
          if (!{'PATH', 'TEMP', 'TMP', 'TMPDIR'}.contains(key.toUpperCase()))
            key: value,
        'PATH': '$tools/bin;$tools/busybox/bin;$system32',
        'TEMP': '$here/tmp',
        'TMP': '$here/tmp',
        'TMPDIR': '$here/tmp',
        'WORK': here,
        'DL': downloads.path.replaceAll('\\', '/'),
        'HOST': host.recipeName,
        'ARCHES': processor.recipeName,
        'JOBS': '$jobs',
      },
    );
    // Each build has a log of its own; one that fails leaves it where it is looked for.
    final own = File('$here/build.log');
    final sink = own.openWrite();
    // The two streams are written as they come; a sink takes one `addStream` at a time only.
    final ends = [
      process.stdout.listen(sink.add).asFuture<void>(),
      process.stderr.listen(sink.add).asFuture<void>(),
    ];
    process.stdin.close().ignore();
    final code = await process.exitCode;
    await Future.wait(ends);
    await sink.close();
    if (code != 0) {
      log.parent.createSync(recursive: true);
      own.copySync(log.path);
      final lines = String.fromCharCodes(own.readAsBytesSync()).split('\n');
      throw CannotBuild(
        'caney_libmpv: the build of libmpv failed (exit code $code). Its log is ${log.path}; it ends:\n'
        '${lines.sublist(max(0, lines.length - 25)).join('\n')}\n'
        'It can also be built in a container on Linux (sh recipe/build.sh WORK) and its out folder named in the pubspec: '
        'hooks: user_defines: caney_libmpv: folder.',
      );
    }
    final out = Directory('$here/out');
    if (beside) return out;
    final brought = Directory('${work.path}/out');
    _copy(out, brought);
    return brought;
  } finally {
    if (!beside) {
      try {
        at.deleteSync(recursive: true);
      } on FileSystemException {
        // Left behind.
      }
    }
  }
}

/// The compiler's archive, fetched if need be and held to its pin.
Future<File> _download(
  Directory recipe,
  Directory downloads,
  Processor host,
  String curl,
) async {
  final name = 'llvm-mingw-${host.recipeName}';
  final pin = File('${recipe.path}/pins.windows')
      .readAsLinesSync()
      .map((line) => line.trim().split(RegExp(r'\s+')))
      .firstWhere((fields) => fields.first == name);
  final [_, _, _, _, hash, address, ...] = pin;
  final file = File('${downloads.path}/${address.split('/').last}');
  if (!file.existsSync()) {
    final part = File('${file.path}.part.$pid');
    await _run(curl, [
      '-fsSL',
      '--retry',
      '5',
      '--retry-all-errors',
      '-o',
      part.path,
      address,
    ]);
    try {
      part.renameSync(file.path);
    } on FileSystemException {
      if (!file.existsSync()) rethrow;
    }
  }
  if ((await sha256.bind(file.openRead()).first).toString() != hash) {
    file.deleteSync();
    throw CannotBuild(
      'caney_libmpv: $address did not give the file the recipe names. It was removed: build again.',
    );
  }
  return file;
}

Future<void> _run(String program, List<String> arguments) async {
  final result = await Process.run(program, arguments);
  if (result.exitCode != 0) {
    throw CannotBuild(
      'caney_libmpv: ${program.split('\\').last} ${arguments.join(' ')} failed:\n${result.stderr}',
    );
  }
}

void _copy(Directory from, Directory to) {
  to.createSync(recursive: true);
  for (final each in from.listSync()) {
    final name = each.uri.pathSegments.lastWhere((part) => part.isNotEmpty);
    switch (each) {
      case Directory():
        _copy(each, Directory('${to.path}/$name'));
      case File():
        each.copySync('${to.path}/$name');
    }
  }
}
