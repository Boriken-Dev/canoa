/// Whether the connection asks pages to save data; the desktop app has no such setting.
bool savingData() => false;

/// Completes at once: the desktop app's libraries are not split, so a prefetch has nothing to wait for.
Future<void> untilIdle() => Future<void>.value();
