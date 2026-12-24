// Files dropped and pasted off the web, through caney's own seam for tests: its drop targets and paste keys run as in the app,
// over stand-ins for the system's calls, so no test registers a drop target with the system or reads the person's clipboard.
// ignore_for_file: implementation_imports
import 'dart:typed_data';
import 'dart:ui' show Offset;

import 'package:caney/src/files/desktop_hub.dart';
import 'package:caney/src/files/listen_io.dart';
import 'package:caney/window_files.dart' show WindowFile;
import 'package:flutter_test/flutter_test.dart';

import 'window_file.dart';

/// What is on the stand-in clipboard: text, files by their paths, a picture.
typedef Copied = ({String? text, List<String> files, Uint8List? image});

/// The system's drop calls for each window the app's views are drawn in; a window is its view's id plus 100.
final class StandInDrops implements DropSystem {
  final registered = <int, DropSink>{};

  @override
  int windowOf(int viewId) => 100 + viewId;

  @override
  bool onWindowThread(int window) => true;

  @override
  int register(int window, DropSink sink) {
    registered[window] = sink;
    return 0;
  }

  @override
  String failure(int result) => 'failed $result';

  @override
  void revoke(int window) => registered.remove(window);

  /// The stand-in's points are the view's own logical ones.
  @override
  Offset toView(int window, int x, int y) => Offset(x.toDouble(), y.toDouble());
}

final class _Paths implements DropData {
  _Paths(this.paths);

  @override
  final List<String> paths;

  @override
  bool get hasFiles => paths.isNotEmpty;
}

/// A picture on the clipboard, as caney gives one: a PNG with no path.
final class _Picture implements WindowFile {
  _Picture(this._bytes);

  final Uint8List _bytes;

  @override
  String get name => 'image.png';

  @override
  String? get mimeType => 'image/png';

  @override
  int? get size => null;

  @override
  String? get path => null;

  @override
  Future<Uint8List> readAsBytes() async => _bytes;
}

/// The clipboard as caney reads it for a paste key: files over a picture, and the text beside them.
final class StandInClipboard implements ClipboardReader {
  /// What is copied now; null is an empty clipboard.
  Copied Function()? copied;

  /// How many times a paste key read it.
  int reads = 0;

  @override
  ClipContents? read({required bool withText}) {
    reads++;
    final now = copied?.call();
    final hasText = now?.text?.isNotEmpty ?? false;
    final hasFiles = now != null && (now.files.isNotEmpty || now.image != null);
    if (!hasFiles || (hasText && !withText)) return (hasText: hasText, hasFiles: hasFiles, files: const []);
    return (
      hasText: hasText,
      hasFiles: true,
      files: now.files.isNotEmpty ? [for (final path in now.files) TextWindowFile.at(path)] : [_Picture(now.image!)],
    );
  }
}

final standInDrops = StandInDrops();
final standInClipboard = StandInClipboard();

/// Puts the stand-ins in place of the system's drops and pastes, for every test of the file.
void useStandInFiles() {
  desktopFilesForTesting = DesktopFiles(drops: standInDrops, clipboard: standInClipboard);
}

/// Drops [paths] at [where], a point of the view [viewId] (the test's own by default), as the system does: the drag enters there and
/// is dropped. Answers whether an area took it.
Future<bool> dropFiles(WidgetTester tester, List<String> paths, Offset where, {int? viewId}) async {
  final sink = standInDrops.registered[100 + (viewId ?? tester.view.viewId)];
  if (sink == null) return false;
  final data = _Paths(paths);
  final x = where.dx.round(), y = where.dy.round();
  sink.enter(data, x, y, dropEffectCopy);
  final effect = sink.drop(data, x, y, dropEffectCopy);
  await tester.pump();
  return effect == dropEffectCopy;
}
