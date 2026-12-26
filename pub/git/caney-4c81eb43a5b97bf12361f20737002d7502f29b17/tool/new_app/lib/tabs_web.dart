import 'dart:js_interop';

import 'package:web/web.dart' as web;

import 'settings.dart';

/// Keeps [settings] the same in every open tab of the app, so that none writes old ones over what another kept.
///
/// The browser tells the other tabs when one changes its storage, but not a tab that it has stopped: that one looks again when it
/// is back.
void followTabs(Settings settings) {
  web.window.addEventListener(
    'storage',
    ((web.StorageEvent event) {
      // Null: all of it was cleared.
      if (event.key case null || 'new_app.settings') settings.take();
    }).toJS,
  );
  final back = ((web.Event _) {
    if (!web.document.hidden) settings.take();
  }).toJS;
  web.window.addEventListener('pageshow', back);
  web.document.addEventListener('visibilitychange', back);
}
