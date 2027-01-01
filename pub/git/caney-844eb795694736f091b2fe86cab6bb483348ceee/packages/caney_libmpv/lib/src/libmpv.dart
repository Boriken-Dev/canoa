/// Which folder libmpv is taken from, in plain Dart: a build hook calls it, and no app does.
library;

import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:crypto/crypto.dart';

/// The processors the recipe builds for, under its names.
enum Processor {
  x64('x86_64', 'windows-x64'),
  arm64('aarch64', 'windows-arm64');

  const Processor(this.recipeName, this.flutterName);

  final String recipeName;

  /// Flutter's name of the platform, which the plugin's CMake asks by.
  final String flutterName;
}

/// A folder laid out as the recipe's `out`: `windows-<processor>/` beside `licenses/`.
class LibmpvFolder {
  const LibmpvFolder(this.root, this.processor);

  final Directory root;
  final Processor processor;

  String get _of => '${root.path}/windows-${processor.recipeName}';

  File get library => File('$_of/libmpv-2.dll');
  File get importLibrary => File('$_of/libmpv.dll.a');
  Directory get headers => Directory('$_of/include/mpv');

  /// The files media_kit needs, and media_kit_video links with.
  List<File> get files => [
    library,
    importLibrary,
    for (final name in ['client.h', 'render.h', 'render_gl.h'])
      File('${headers.path}/$name'),
  ];

  /// What is not there, as paths under [root].
  List<String> missing() => [
    for (final file in files)
      if (!file.existsSync()) file.path.substring(root.path.length + 1),
  ];
}

/// libmpv cannot be had: [message] says what is missing and what gets it.
class CannotBuild implements Exception {
  CannotBuild(this.message);

  final String message;

  @override
  String toString() => message;
}

/// The name of a recipe: every file of it but its pages, by path and content.
String recipeHash(Directory recipe) {
  // A folder's path may end in a separator, as one made of a URI does.
  final root = recipe.path.replaceFirst(RegExp(r'[\\/]+$'), '');
  final files = {
    for (final each in recipeFiles(recipe))
      each.path.substring(root.length + 1).replaceAll('\\', '/'): each,
  }.entries.toList()..sort((a, b) => a.key.compareTo(b.key));
  final all = [
    for (final MapEntry(key: name, value: file) in files)
      '$name ${sha256.convert(file.readAsBytesSync())}\n',
  ].join();
  // Short, as the path of a build under it counts.
  return sha256.convert(utf8.encode(all)).toString().substring(0, 12);
}

/// The files of a recipe that decide what it builds.
Iterable<File> recipeFiles(Directory recipe) => recipe
    .listSync(recursive: true)
    .whereType<File>()
    .where((file) => !file.path.endsWith('.md'));

/// The folder to take libmpv from: the [named] one, else [cache]'s, which [build] fills when it holds none.
///
/// [cache] belongs to one recipe, and is null on a computer with nowhere for one. [build] works in the folder it is given,
/// beside the cache's, and answers with the folder that holds the result; only a whole result is moved into place.
Future<LibmpvFolder> chooseLibmpv({
  required Processor processor,
  required Directory? cache,
  required Future<Directory> Function(Directory work) build,
  required void Function(String line) say,
  Directory? named,
}) async {
  if (named != null) {
    final own = LibmpvFolder(named, processor);
    final missing = own.missing();
    if (missing.isEmpty) return own;
    throw CannotBuild(
      'caney_libmpv: the folder ${named.path} lacks ${missing.join(', ')}.\n'
      'It is laid out as the out folder of recipe/build.sh. Fill it, or take `folder` out of the pubspec\'s '
      'hooks: user_defines: caney_libmpv.',
    );
  }

  if (cache == null) {
    throw CannotBuild(
      'caney_libmpv: LOCALAPPDATA is not set, and the cache lies in it.',
    );
  }

  final kept = LibmpvFolder(
    Directory('${cache.path}/${processor.recipeName}'),
    processor,
  );
  if (kept.missing().isEmpty) return kept;

  say(
    'caney_libmpv: building libmpv for Windows ${processor.recipeName} from source, once for this computer: '
    'expect 5 to 30 minutes and 250 MB of downloads.',
  );
  cache.createSync(recursive: true);
  _removeStopped(cache);
  // A short name: the sources lie deep, and Windows stops most tools at 260 characters of path.
  final work = Directory(
    '${cache.path}/w${Random().nextInt(1 << 32).toRadixString(16)}',
  )..createSync();
  File('${work.path}/started').createSync();
  try {
    final out = LibmpvFolder(await build(work), processor);
    final missing = out.missing();
    if (missing.isNotEmpty) {
      throw CannotBuild(
        'caney_libmpv: the build ended without ${missing.join(', ')}.',
      );
    }
    for (final file in out.files) {
      file.setLastModifiedSync(_recipeDate);
    }
    _moveInto(out, kept);
    return kept;
  } finally {
    _deleteQuietly(work);
  }
}

/// The recipe's SOURCE_DATE_EPOCH. The hook names the files as what it depends on, and Flutter takes one newer than the
/// start of the build for one changed under it: it logs an error and runs the hook again.
final _recipeDate = DateTime.utc(2026, 12, 20);

/// A build that was stopped leaves its folder, gigabytes of it: one begun half a day ago no longer runs.
void _removeStopped(Directory cache) {
  for (final each in cache.listSync().whereType<Directory>()) {
    final started = File('${each.path}/started');
    if (started.existsSync() &&
        DateTime.now().difference(started.lastModifiedSync()) >
            const Duration(hours: 12)) {
      _deleteQuietly(each);
    }
  }
}

/// Renames [built] to [kept]'s place, which one of two builds at once does first; the other takes that one's.
void _moveInto(LibmpvFolder built, LibmpvFolder kept) {
  // What lost a file is taken out of the way first.
  if (kept.root.existsSync() && kept.missing().isNotEmpty) {
    try {
      final old = kept.root.renameSync(
        '${kept.root.path}.old-$pid-${Random().nextInt(1 << 32)}',
      );
      _deleteQuietly(old);
    } on FileSystemException {
      // Another build took it away.
    }
  }
  try {
    built.root.renameSync(kept.root.path);
  } on FileSystemException {
    if (kept.missing().isNotEmpty) rethrow;
  }
}

/// A file held open, by a scanner say, keeps a folder from going; what is left over harms nothing.
void _deleteQuietly(Directory folder) {
  try {
    if (folder.existsSync()) folder.deleteSync(recursive: true);
  } on FileSystemException {
    // Left behind.
  }
}

/// Lays the texts an app hands on with [from]'s library, one a part, in [to], where `caney:notices --texts` takes them.
void stageNotices(LibmpvFolder from, Directory to) {
  final notices = Directory('${from.root.path}/notices');
  if (to.existsSync()) to.deleteSync(recursive: true);
  if (!notices.existsSync()) return;
  to.createSync(recursive: true);
  for (final text in notices.listSync().whereType<File>()) {
    text.copySync('${to.path}/${text.uri.pathSegments.last}');
  }
}

/// Lays [from]'s import library and headers under [to] as media_kit_video's CMake looks for them.
void stage(LibmpvFolder from, Directory to) {
  final include = Directory('${to.path}/include');
  if (include.existsSync()) include.deleteSync(recursive: true);
  include.createSync(recursive: true);
  from.importLibrary.copySync('${to.path}/libmpv.dll.a');
  for (final header in from.headers.listSync().whereType<File>()) {
    header.copySync('${include.path}/${header.uri.pathSegments.last}');
  }
}
