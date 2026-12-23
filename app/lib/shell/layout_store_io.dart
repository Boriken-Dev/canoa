import 'dart:io';

import 'package:caney/shell.dart' show LayoutStore, MemoryLayoutStore;

/// A file named [name] (`layout.json`) beside canoa.cfg at [configPath]; in memory when there is no such place.
LayoutStore platformLayoutStore({String? configPath, String name = 'layout.json'}) => configPath == null
    ? MemoryLayoutStore()
    : FileLayoutStore('${File(configPath).parent.path}${Platform.pathSeparator}$name');

/// One file, written whole through a file beside it.
final class FileLayoutStore implements LayoutStore {
  FileLayoutStore(this.path);
  final String path;

  @override
  Future<String?> read() async {
    final file = File(path);
    return await file.exists() ? file.readAsString() : null;
  }

  @override
  Future<void> write(String text) async {
    final file = File(path);
    await file.parent.create(recursive: true);
    final next = File('$path.new');
    await next.writeAsString(text, flush: true);
    await next.rename(path);
  }
}
