import 'dart:ui' show Size;

import 'package:caney/caney.dart';
import 'package:flutter/widgets.dart' show BuildContext, VoidCallback, WidgetBuilder;

import '../brand.dart';
import '../desktop/control_client.dart' show hostWords;
import '../l10n/app_text.dart';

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

/// A window that did not open, and why as [AppWindows.lastRefusal] says it.
final class WindowNotOpened implements Exception {
  const WindowNotOpened(this.why);

  final WindowRefusal? why;

  @override
  String toString() => 'WindowNotOpened(${why?.name})';
}

/// Opens the window [request] asks for, or throws [WindowNotOpened]. The window is asked for before anything is awaited, as a
/// browser opens one only inside the click that asked for it.
AppWindowHandle openWindow(AppWindows windows, WindowRequest request) {
  final window = windows.open(request);
  if (window == null) throw WindowNotOpened(windows.lastRefusal);
  return window;
}

/// What says that a window did not open, taken from [context] now, as the window is asked for before anything is awaited and the
/// answer may come after the widget is gone. A refusal is said in the shell's own words, with a button to try again where the browser
/// blocked it and the call has a `tryAgain`; anything else with its reason. It is said once, wherever the window was asked for.
void Function(Object error, {VoidCallback? tryAgain}) windowFailure(BuildContext context) {
  final notices = ShellNotices.maybeOf(context);
  final words = ShellWords.of(context);
  final text = AppText.of(context);
  return (error, {tryAgain}) {
    if (notices == null) return;
    if (error is! WindowNotOpened) return notices.show(text('window.failed', {'why': hostWords(error)}), kind: NoticeKind.error);
    notices.show(
      words.windowRefused(error.why),
      kind: NoticeKind.warning,
      action: error.why == WindowRefusal.blocked && tryAgain != null
          ? NoticeAction(
              label: words.tryAgain,
              onPressed: () {
                notices.dismiss();
                tryAgain();
              },
            )
          : null,
    );
  };
}
