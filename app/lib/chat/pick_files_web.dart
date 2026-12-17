import 'dart:async';
import 'dart:js_interop';

import 'package:file_selector/file_selector.dart' show XFile;
import 'package:web/web.dart' as web;

import 'picked_file.dart';

/// The files the person picks in the browser's dialog, each read from its own `File`: the stock picker's files are read through a
/// `blob:` address, which the served page's connect policy refuses.
Future<List<XFile>> pickFiles() {
  final input = web.document.createElement('input') as web.HTMLInputElement
    ..type = 'file'
    ..multiple = true
    ..style.display = 'none';
  final done = Completer<List<XFile>>();
  input.addEventListener(
    'change',
    ((web.Event _) {
      final chosen = input.files;
      done.complete([
        if (chosen != null)
          for (var at = 0; at < chosen.length; at++) _wrap(chosen.item(at)!),
      ]);
    }).toJS,
  );
  input.addEventListener('cancel', ((web.Event _) => done.complete(const [])).toJS);
  // Some browsers only report a choice for an input that is in the page.
  web.document.body?.append(input);
  input.click();
  // A JS interop member cannot be torn off for dart2js, so it is called from a closure.
  return done.future.whenComplete(() => input.remove());
}

XFile _wrap(web.File file) => PickedXFile(
  name: file.name,
  length: file.size,
  mimeType: file.type.isEmpty ? null : file.type,
  modified: DateTime.fromMillisecondsSinceEpoch(file.lastModified),
  read: () async => (await file.arrayBuffer().toDart).toDart.asUint8List(),
);
