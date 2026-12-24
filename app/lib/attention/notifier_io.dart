import 'dart:async';
import 'dart:io' show Platform;

import 'package:flutter/foundation.dart';

import '../desktop/desktop_platform.dart';
import '../desktop/desktop_platform_native.dart';
import '../desktop/tray_icon.dart' show writeNoticeIcon;

/// The file of the icon Windows shows on the app's notices, from the brand's mark; null elsewhere, which has no use for one, and
/// where it cannot be written, which leaves the notices without an icon of their own.
Future<String?> noticeIcon() async {
  if (!Platform.isWindows) return null;
  try {
    return await writeNoticeIcon();
  } on Object catch (error) {
    debugPrint('the icon of the notices could not be written: $error');
    return null;
  }
}

/// Whether the person is looking at the app's main window, from the window's own state, which says minimized and hidden apart
/// from unfocused; [attended] is not needed for it.
VoidCallback watchAttention(ValueListenable<bool> attended, void Function(bool attended) onChange, {DesktopPlatform? platform}) {
  final window = platform ?? NativeDesktopPlatform();
  Future<bool> looked() async {
    try {
      return await window.isVisible() && !await window.isMinimized() && await window.isFocused();
    } on Object {
      return true;
    }
  }

  final watcher = _Watcher(() async => onChange(await looked()));
  try {
    window.addListener(watcher);
  } on Object catch (error) {
    debugPrint('the window cannot be watched: $error');
    return () {};
  }
  unawaited(looked().then(onChange));
  return () => window.removeListener(watcher);
}

/// Asks again whether the window is looked at each time its focus or its state changes.
final class _Watcher extends DesktopListener {
  _Watcher(this._changed);

  final void Function() _changed;

  @override
  void onWindowFocus() => _changed();

  @override
  void onWindowBlur() => _changed();

  @override
  void onWindowMinimize() => _changed();

  @override
  void onWindowRestore() => _changed();

  @override
  void onWindowShow() => _changed();

  @override
  void onWindowHide() => _changed();
}
