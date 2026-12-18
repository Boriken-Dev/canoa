import 'dart:async';
import 'dart:ui' show Size;

import 'package:caney/caney.dart';
import 'package:flutter/widgets.dart' show SizedBox, VoidCallback, WidgetBuilder;

import '../brand.dart';

// What Canoa asks of its windows: caney opens them (native on the desktop, browser windows that are views of the running app, a
// second copy of the app over a link as the fallback); this says what a conversation, a file's viewer or a terminal asks for.

/// How big a window for a conversation opens.
const Size popoutSize = Size(560, 780);

/// What a window that is another page draws in place of a conversation: a file's viewer or a terminal, and what that page needs to
/// know to draw it. The page asks the page that opened it for the rest over its link.
final class PopoutItem {
  const PopoutItem(this.kind, [this.args = const {}]);

  /// The viewer of one file.
  static const file = 'file';

  /// The shells of a session.
  static const terminal = 'terminal';

  final String kind;
  final Map<String, String> args;
}

/// What a window that shows a conversation is named: [WindowRequest.kind] of a request that holds no [PopoutItem].
const String conversationKind = 'conversation';

/// The title of a window showing [title]: the app's name follows it.
String windowTitled(String title) => '$title - ${Brand.name}';

/// The request for a window titled [title] (already [windowTitled]), [size] big and drawn with [look] and [density] (the names of the
/// app's own settings).
///
/// A window of this engine draws [builder]'s widget. A window that is a second copy of the app cannot: it is told [item] to show, or
/// the conversation of [session] (the browser extension's worker keeps the tab it works with by it), and [onClosed] runs once the
/// window is gone, however it went.
WindowRequest popoutRequest({
  required String title,
  required String look,
  required String density,
  String? session,
  Size size = popoutSize,
  WidgetBuilder? builder,
  PopoutItem? item,
  VoidCallback? onClosed,
}) => WindowRequest(
  kind: item?.kind ?? conversationKind,
  title: title,
  size: size,
  builder: builder ?? (_) => const SizedBox.shrink(),
  // A second copy of the app starts at this page's own path with what it is told added to the address.
  location: Uri(path: Uri.base.path),
  args: {
    'look': look,
    'density': density,
    'session': ?session,
    if (item != null) for (final MapEntry(:key, :value) in item.args.entries) '$itemPrefix$key': value,
  },
  onClosed: onClosed,
);

/// What an item's own arguments are named among a request's.
const String itemPrefix = 'item.';

/// Whether a window of [windows] that is a second copy of the app can be given a file or a terminal to show: it draws it from what its
/// link serves. The browser extension's worker opens windows that show a conversation only.
bool windowsLinkItems(AppWindows windows) => windows is! BackendWindows;

/// Opens the window [request] asks for, or throws [StateError] saying why it could not. The window is asked for before anything is
/// awaited, as a browser opens one only inside the click that asked for it.
Future<AppWindowHandle> openWindow(AppWindows windows, WindowRequest request) async {
  final window = windows.open(request);
  if (window == null) {
    throw StateError(switch (windows.lastRefusal) {
      WindowRefusal.blocked => 'The browser did not open the window: allow pop-ups for this page',
      WindowRefusal.inline => 'The window was asked to stay in the page',
      _ => 'This platform has no windows of its own for this',
    });
  }
  // A window the browser extension's worker makes exists after this returns.
  if (window is BackendWindow) await window.opened;
  return window;
}
