import 'dart:async';

import 'idle_prefetch_native.dart' if (dart.library.js_interop) 'idle_prefetch_web.dart' as platform;

/// Loads the libraries the web build keeps out of the file the page starts with, in the background once the first frame is drawn and
/// the browser is idle, so the first time the person opens one it is already there.
///
/// Nothing is fetched on a connection that asks to save data, and a failed load is left for the page's own load to report when it
/// is opened. Where the code is not split (the desktop app, a test) the loads finish at once and cost nothing.
///
/// [loads] are the `loadLibrary` of each deferred import, started one after another so they do not compete with each other or
/// with what the person is doing. [idle] says when the page is idle and defaults to the browser's own idle callback.
Future<void> prefetchWhenIdle(
  Iterable<Future<void> Function()> loads, {
  Future<void> Function()? idle,
  bool Function()? savingData,
}) async {
  if ((savingData ?? platform.savingData)()) return;
  await (idle ?? platform.untilIdle)();
  for (final load in loads) {
    try {
      await load();
    } on Object {
      // The page that needs the library asks again and shows the failure.
    }
    // The browser gets a turn between two parts.
    await (idle ?? platform.untilIdle)();
  }
}
