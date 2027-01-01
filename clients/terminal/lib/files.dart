/// Paths an `@` offers: relative, with `/`, a folder ending in `/`.
library;

import 'dart:io';

/// How many names one listing reads. The screen shows fewer and counts the rest.
const scanLimit = 400;

/// [entries] whose path starts with [prefix]. An empty prefix is the top level.
/// A prefix that leaves the folder names nothing.
List<String> matchingPaths(Iterable<String> entries, String prefix) {
  final wanted = prefix.replaceAll('\\', '/');
  if (_leaves(wanted)) return const [];
  final lower = wanted.toLowerCase();
  final found = <String>[];
  for (final entry in entries) {
    if (_dotted(entry)) continue;
    if (lower.isEmpty) {
      if (_top(entry)) found.add(entry);
    } else if (entry.toLowerCase().startsWith(lower)) {
      found.add(entry);
    }
  }
  return found;
}

/// The names under [folder] that start with [prefix]. Dot names and links are skipped.
Future<List<String>> filesInFolder(String folder, String prefix) async {
  final wanted = prefix.replaceAll('\\', '/');
  if (_leaves(wanted)) return const [];
  final lower = wanted.toLowerCase();
  final found = <String>[];
  final pending = <(Directory, String)>[(Directory(folder), '')];
  var scanned = 0;
  while (pending.isNotEmpty && scanned < scanLimit) {
    final (dir, rel) = pending.removeAt(0);
    final List<FileSystemEntity> children;
    try {
      children = await dir.list(followLinks: false).toList();
    } on FileSystemException {
      continue;
    }
    children.sort(
      (a, b) =>
          _base(a.path).toLowerCase().compareTo(_base(b.path).toLowerCase()),
    );
    for (final entity in children) {
      if (scanned >= scanLimit) break;
      if (entity is Link) continue;
      final name = _base(entity.path);
      if (name.isEmpty || name.startsWith('.')) continue;
      scanned++;
      final directory = entity is Directory;
      final shown = directory ? '$rel$name/' : '$rel$name';
      final matches = lower.isEmpty
          ? rel.isEmpty
          : shown.toLowerCase().startsWith(lower);
      if (matches) found.add(shown);
      if (directory &&
          lower.isNotEmpty &&
          lower.startsWith(shown.toLowerCase())) {
        pending.add((Directory(entity.path), shown));
      }
    }
  }
  return found;
}

bool _leaves(String prefix) =>
    prefix.startsWith('/') || prefix.contains('..') || prefix.contains(':');

bool _dotted(String entry) =>
    entry.split('/').any((part) => part.startsWith('.') && part.isNotEmpty);

bool _top(String entry) {
  final bare = entry.endsWith('/')
      ? entry.substring(0, entry.length - 1)
      : entry;
  return !bare.contains('/');
}

String _base(String path) {
  final at = path.lastIndexOf(RegExp(r'[/\\]'));
  return at < 0 ? path : path.substring(at + 1);
}
