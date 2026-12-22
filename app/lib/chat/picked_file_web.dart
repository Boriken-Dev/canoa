import 'dart:js_interop';

import 'package:file_selector/file_selector.dart' show XFile;
import 'package:web/web.dart' as web;

import 'picked_file.dart';

/// [file], read from the `File` itself; see [PickedXFile].
XFile pickedFileOf(web.File file) => PickedXFile(
  name: file.name,
  length: file.size,
  mimeType: file.type.isEmpty ? null : file.type,
  modified: DateTime.fromMillisecondsSinceEpoch(file.lastModified),
  read: () async => (await file.arrayBuffer().toDart).toDart.asUint8List(),
);
