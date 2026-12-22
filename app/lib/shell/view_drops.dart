import 'dart:ui' show Offset, VoidCallback;

import 'package:file_selector/file_selector.dart' show XFile;

export 'view_drops_none.dart' if (dart.library.js_interop) 'view_drops_web.dart';

/// What listens for a file dropped in a view's document: [accepts] says whether a point, in the view's own coordinates, is a place
/// that takes files, [onFiles] gets them; the result lets go.
typedef FileDropListener = VoidCallback Function(int? viewId, {required bool Function(Offset where) accepts, required void Function(List<XFile> files) onFiles});
