import 'package:caney/caney.dart' show WindowCopy, WindowLaunch;
import 'package:coqui_acp_chat/experimental.dart' show ChatViewLink;
import 'package:flutter/widgets.dart' show Widget;

import 'link_stream.dart';
import 'platform_io.dart' if (dart.library.js_interop) 'platform_web.dart' as platform;
import 'popout_launch.dart';

/// Runs [app] with the windows this platform opens, which it reads with `AppWindows.of`: native ones on a desktop, browser windows
/// that are views of the running app when the page started in multi-view mode (`web/flutter_bootstrap.js`) and otherwise second
/// copies of the app, and the browser extension's worker's for the extension's pages.
void startApp(Widget app) => platform.startApp(app);

/// The launch this process was started with when it is a window that is a second copy of the app, from its address; null for the app
/// itself and for a desktop, whose windows are of its own engine.
PopoutLaunch? popoutLaunch() {
  final WindowLaunch? launch = WindowCopy.launch;
  return launch == null ? null : PopoutLaunch.of(launch);
}

/// The page's end of the link to the page that holds the conversation.
Future<ChatViewLink> connectPopout(PopoutLaunch launch) async => WindowViewLink(WindowCopy.connect(launch.toWindow()));

/// Gets the page ready (its title).
Future<void> preparePopoutWindow(PopoutLaunch launch) async => WindowCopy.prepare(launch.toWindow());

/// Closes this page, which is a window that is a second copy of the app.
Future<void> closePopoutWindow() async => WindowCopy.closeSelf();
