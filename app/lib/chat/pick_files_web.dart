import 'dart:async';
import 'dart:js_interop';

import 'package:file_selector/file_selector.dart' show XFile;
import 'package:web/web.dart' as web;

import '../shell/view_window.dart';
import 'picked_file_web.dart';

/// The files the person picks in the browser's dialog, each read from its own `File`: the stock picker's files are read through a
/// `blob:` address, which the served page's connect policy refuses. The dialog is asked for through the document of the window the
/// view [viewId] is drawn in, which is the one the click was in: a browser opens it for the window that has the person's click.
Future<List<XFile>> pickFiles({int? viewId}) {
  final document = documentOfView(viewId);
  final input = document.createElement('input') as web.HTMLInputElement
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
          for (var at = 0; at < chosen.length; at++) pickedFileOf(chosen.item(at)!),
      ]);
    }).toJS,
  );
  input.addEventListener('cancel', ((web.Event _) => done.complete(const [])).toJS);
  // Some browsers only report a choice for an input that is in the page.
  document.body?.append(input);
  input.click();
  // A JS interop member cannot be torn off for dart2js, so it is called from a closure.
  return done.future.whenComplete(() => input.remove());
}
