import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:local_notifier/local_notifier.dart';

import '../brand.dart';
import '../desktop/desktop_platform.dart';
import '../desktop/desktop_platform_native.dart';
import 'notifier.dart';

Notifier createNotifier() => DesktopNotifier();

/// Windows' toasts and Linux's freedesktop notifications, through libnotify. Nothing is prepared until the first one is shown,
/// so a person who never gets one leaves no trace: on Windows the first one creates a Start menu shortcut named Canoa to this
/// program, which Windows needs to show a toast for a program not installed from a package.
final class DesktopNotifier implements Notifier {
  DesktopNotifier({DesktopPlatform? platform}) : _platform = platform ?? NativeDesktopPlatform();

  final DesktopPlatform _platform;
  void Function(String sessionId)? _onOpen;
  bool? _ready;

  /// The notifications shown and not yet chosen or closed, which keep their callbacks alive.
  final Set<LocalNotification> _shown = {};

  @override
  Future<void> initialize(void Function(String sessionId) onOpen) async => _onOpen = onOpen;

  Future<bool> _prepare() async {
    if (_ready != null) return _ready!;
    try {
      await localNotifier.setup(appName: Brand.name);
      _ready = true;
    } on Object catch (error) {
      debugPrint('notifications are unavailable: $error');
      _ready = false;
    }
    return _ready!;
  }

  @override
  Future<bool> get available async => Platform.isWindows || Platform.isLinux;

  @override
  Future<bool> requestPermission() async => true;

  Future<bool> _attended() async {
    try {
      return await _platform.isVisible() && !await _platform.isMinimized() && await _platform.isFocused();
    } on Object {
      return true;
    }
  }

  /// The window's own state, which says minimized and hidden apart from unfocused; [attended] is not needed for it.
  @override
  VoidCallback watchAttention(ValueListenable<bool> attended, void Function(bool attended) onChange) {
    final watcher = _Watcher(() async => onChange(await _attended()));
    try {
      _platform.addListener(watcher);
    } on Object catch (error) {
      debugPrint('the window cannot be watched: $error');
      return () {};
    }
    unawaited(_attended().then(onChange));
    return () => _platform.removeListener(watcher);
  }

  @override
  Future<void> show({required String title, required String body, required String sessionId}) async {
    if (!await available || !await _prepare()) return;
    final notification = LocalNotification(title: title, body: body);
    notification
      ..onClick = () {
        _shown.remove(notification);
        _onOpen?.call(sessionId);
      }
      ..onClose = (_) => _shown.remove(notification);
    _shown.add(notification);
    try {
      await notification.show();
    } on Object catch (error) {
      _shown.remove(notification);
      debugPrint('a notification was not shown: $error');
    }
  }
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
