import 'dart:js_interop';
import 'dart:ui' show Offset, VoidCallback;

import 'package:file_selector/file_selector.dart' show XFile;
import 'package:web/web.dart' as web;

import '../chat/picked_file_web.dart';
import 'view_window.dart';

/// Listens for a file dropped in the document of the window the view [viewId] is drawn in (the page's own when it is null), and
/// gives the files to [onFiles] when the drop is where [accepts] says, a point in the view's own coordinates.
///
/// A drag over the document is always answered, wherever it is, so the browser never opens a file that missed the target and takes the
/// window away from the app. A view moved to a window of its own gets its drops in that window's document, not the opener's.
VoidCallback listenFileDrops(int? viewId, {required bool Function(Offset where) accepts, required void Function(List<XFile> files) onFiles}) {
  final document = documentOfView(viewId);
  final host = hostOfView(viewId);
  Offset inView(web.DragEvent event) {
    final box = host?.getBoundingClientRect();
    return Offset(event.clientX - (box?.left ?? 0), event.clientY - (box?.top ?? 0));
  }

  final over = ((web.Event event) {
    event.preventDefault();
    (event as web.DragEvent).dataTransfer?.dropEffect = 'copy';
  }).toJS;
  final drop = ((web.Event event) {
    event.preventDefault();
    final drag = event as web.DragEvent;
    if (!accepts(inView(drag))) return;
    final chosen = drag.dataTransfer?.files;
    if (chosen == null || chosen.length == 0) return;
    // The browser empties the drag's data once the handler returns, so each `File` is taken now and read later.
    final files = <XFile>[for (var at = 0; at < chosen.length; at++) pickedFileOf(chosen.item(at)!)];
    event.stopImmediatePropagation();
    onFiles(files);
  }).toJS;
  document.addEventListener('dragover', over, true.toJS);
  document.addEventListener('drop', drop, true.toJS);
  return () {
    document.removeEventListener('dragover', over, true.toJS);
    document.removeEventListener('drop', drop, true.toJS);
  };
}
