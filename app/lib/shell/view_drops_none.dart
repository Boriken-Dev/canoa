import 'dart:ui' show Offset, VoidCallback;

import 'package:file_selector/file_selector.dart' show XFile;

/// Only a browser delivers a drop through its document; elsewhere the platform's drop target does, and nothing listens here.
VoidCallback listenFileDrops(int? viewId, {required bool Function(Offset where) accepts, required void Function(List<XFile> files) onFiles}) =>
    () {};
