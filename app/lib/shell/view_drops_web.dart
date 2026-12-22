import 'dart:js_interop';
import 'dart:ui' show Offset, VoidCallback;

import 'package:file_selector/file_selector.dart' show XFile;
import 'package:web/web.dart' as web;

import '../chat/picked_file_web.dart';
import 'view_window.dart';

typedef _Place = ({bool Function(Offset where) accepts, void Function(List<XFile> files) onFiles});

/// The places listening in the document of one view, and the one pair of listeners that answers for all of them.
class _Hub {
  _Hub(this.viewId) : document = documentOfView(viewId), host = hostOfView(viewId) {
    document.addEventListener('dragover', _over, true.toJS);
    document.addEventListener('drop', _drop, true.toJS);
  }

  final int? viewId;
  final web.Document document;
  final web.Element? host;
  final places = <_Place>[];

  late final JSFunction _over = ((web.Event event) {
    final drag = event as web.DragEvent;
    // Only a drag that carries files is answered; a drag of text inside a field is the browser's own.
    if (!_carriesFiles(drag)) return;
    event.preventDefault();
    drag.dataTransfer?.dropEffect = _taker(drag) == null ? 'none' : 'copy';
  }).toJS;

  late final JSFunction _drop = ((web.Event event) {
    final drag = event as web.DragEvent;
    if (!_carriesFiles(drag)) return;
    // Cancelled wherever it lands, so the browser never opens the file and takes the window away from the app.
    event.preventDefault();
    final place = _taker(drag);
    if (place == null) return;
    final chosen = drag.dataTransfer?.files;
    if (chosen == null || chosen.length == 0) return;
    // The browser empties the drag's data once the handler returns, so each `File` is taken now and read later.
    final files = <XFile>[for (var at = 0; at < chosen.length; at++) pickedFileOf(chosen.item(at)!)];
    event.stopImmediatePropagation();
    place.onFiles(files);
  }).toJS;

  bool _carriesFiles(web.DragEvent event) {
    final types = event.dataTransfer?.types;
    if (types == null) return false;
    for (var at = 0; at < types.length; at++) {
      if (types[at].toDart == 'Files') return true;
    }
    return false;
  }

  _Place? _taker(web.DragEvent event) {
    final box = host?.getBoundingClientRect();
    final where = Offset(event.clientX - (box?.left ?? 0), event.clientY - (box?.top ?? 0));
    for (final place in places.toList()) {
      if (place.accepts(where)) return place;
    }
    return null;
  }

  void close() {
    document.removeEventListener('dragover', _over, true.toJS);
    document.removeEventListener('drop', _drop, true.toJS);
  }
}

final _hubs = <int?, _Hub>{};

/// Listens for a file dropped in the document of the window the view [viewId] is drawn in (the page's own when it is null), and
/// gives the files to [onFiles] when the drop is where [accepts] says, a point in the view's own coordinates.
///
/// A drag that carries files is always answered, wherever it is, so the browser never opens a file that missed every place and takes the
/// window away from the app; it shows that it cannot be dropped (`none`) where no place accepts, and `copy` where one does. A view moved
/// to a window of its own gets its drops in that window's document, not the opener's.
VoidCallback listenFileDrops(int? viewId, {required bool Function(Offset where) accepts, required void Function(List<XFile> files) onFiles}) {
  final hub = _hubs.putIfAbsent(viewId, () => _Hub(viewId));
  final place = (accepts: accepts, onFiles: onFiles);
  hub.places.add(place);
  return () {
    hub.places.remove(place);
    if (hub.places.isEmpty && identical(_hubs[viewId], hub)) {
      _hubs.remove(viewId);
      hub.close();
    }
  };
}
