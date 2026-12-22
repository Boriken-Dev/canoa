import 'dart:js_interop';
import 'dart:ui_web' as ui_web;

import 'package:web/web.dart' as web;

/// The element a Flutter view is drawn into, or null when [viewId] is null or names no view.
web.Element? hostOfView(int? viewId) {
  if (viewId == null) return null;
  try {
    final host = ui_web.views.getHostElement(viewId);
    // Not `isA<web.Node>()`: that is an `instanceof` of this window's `Node`, which a node of another window is not.
    if (host != null && host.isA<JSObject>()) return host as web.Element;
  } on Object {
    // A view that is gone has no host: the page's window is the one left.
  }
  return null;
}

/// The browser window a Flutter view is drawn in: the page's own for the first view, and the window a view was moved to (a pop-up
/// the page opened) for another. A browser delivers a person's key, paste, drop and copy to the document they are in, so a listener or
/// a copy command for a view's content has to act through this window, not through `web.window`, which is the opener's.
/// The page's window when [viewId] is null or names no view.
web.Window windowOfView(int? viewId) => hostOfView(viewId)?.ownerDocument?.defaultView ?? web.window;

/// The document of the window [viewId] is drawn in; see [windowOfView].
web.Document documentOfView(int? viewId) => windowOfView(viewId).document;
