import 'dart:ui' show Size;

import 'package:caney/caney.dart';
import 'package:flutter/widgets.dart' show VoidCallback, WidgetBuilder;

import '../brand.dart';

// What Canoa asks of its windows: caney opens them (Flutter's own on the desktop, browser windows that are views of the running app
// on the web); this says what a conversation, a file's viewer or a terminal asks for. Where a browser cannot show such a view there
// is no window, and the content stays in the page.

/// How big a window for a conversation opens.
const Size popoutSize = Size(560, 780);

/// What a window that shows a conversation is named: [WindowRequest.kind] of its request.
const String conversationKind = 'conversation';

/// The title of a window showing [title]: the app's name follows it.
String windowTitled(String title) => '$title - ${Brand.name}';

/// The request for a window titled [title] (already [windowTitled]) and [size] big, which draws [builder]'s widget; [onClosed] runs
/// once the window is gone, however it went.
WindowRequest popoutRequest({
  required String title,
  required WidgetBuilder builder,
  String kind = conversationKind,
  Size size = popoutSize,
  VoidCallback? onClosed,
}) => WindowRequest(kind: kind, title: title, size: size, builder: builder, onClosed: onClosed);

/// Opens the window [request] asks for, or throws [StateError] saying why it could not. The window is asked for before anything is
/// awaited, as a browser opens one only inside the click that asked for it.
AppWindowHandle openWindow(AppWindows windows, WindowRequest request) {
  final window = windows.open(request);
  if (window == null) {
    throw StateError(switch (windows.lastRefusal) {
      WindowRefusal.blocked => 'The browser did not open the window: allow pop-ups for this page',
      WindowRefusal.inline => 'The window was asked to stay in the page',
      _ => 'This platform has no windows of its own for this',
    });
  }
  return window;
}
