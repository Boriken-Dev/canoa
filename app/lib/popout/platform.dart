import 'package:caney/caney.dart' show WebWindowMode, WindowsHost;
import 'package:flutter/widgets.dart' show Widget;

/// Runs [app] with the windows this platform opens, which it reads with `AppWindows.of`: Flutter's own windows on a desktop, and in
/// a browser started in multi-view mode (`web/flutter_bootstrap.js`) browser windows that are views of the running app. A browser
/// that cannot show such a view opens no window: its content stays in the page, and no second copy of the app is started for it.
void startApp(Widget app) => WindowsHost.run(app, webMode: WebWindowMode.views);
