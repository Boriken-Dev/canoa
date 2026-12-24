import 'dart:async';

import 'package:caney/notify.dart';
import 'package:flutter/foundation.dart';

import '../brand.dart';
import 'notifier_stub.dart' if (dart.library.io) 'notifier_io.dart' if (dart.library.js_interop) 'notifier_web.dart'
    as platform;

/// Shows a notice the host sent, outside the window. The host decides which events happen and who is told, and builds the words, so
/// a lock screen or a shared screen never shows a command, a path or anything else the agent sent; this only draws what it is given
/// and says whether the person is looking at the window.
abstract interface class Notifier {
  /// Prepares to show notifications; [onOpen] is given the id of the session whose notification the person chose.
  Future<void> initialize(void Function(String sessionId) onOpen);

  /// Whether the person must be asked before a notice is shown here: a browser, and macOS.
  bool get asks;

  /// Asks the person for leave to notify, when they were not asked; true when it is given. Called in the person's click.
  Future<bool> requestPermission();

  /// Why notices cannot be shown here, in a sentence, after a [requestPermission] that answered false; null when nothing was said.
  String? get problem;

  /// Calls [onChange] with whether the person is looking at the app each time that changes, and once now, until the returned
  /// function is called. [attended] is the app's windows' own answer (`AppWindows.attended`): a browser's is the page and every
  /// window of it, so one an undocked conversation is in counts.
  VoidCallback watchAttention(ValueListenable<bool> attended, void Function(bool attended) onChange);

  /// Shows one notification for the session [sessionId]; another for the same session replaces it.
  Future<void> show({required String title, required String body, required String sessionId});

  /// Takes back the notice shown for [sessionId], if one is.
  void withdraw(String sessionId);

  /// Takes back what it shows and lets go of the platform; before the app exits, so no notice is left that nothing would open.
  void dispose();
}

/// This platform's notifier: caney's notices (Windows' toasts, macOS' notification centre, a freedesktop notification server on
/// Linux, a browser's `Notification`), under the app's name. [appIcon] is the absolute path of the icon Windows shows beside it
/// ([noticeAppIcon]); the other platforms take none.
Notifier platformNotifier({String? appIcon}) => AppNotices(
  AppNotifier(appName: Brand.name, appId: noticeAppId(Brand.name), appIcon: appIcon),
  watch: platform.watchAttention,
);

/// The icon file for [platformNotifier]'s `appIcon`: the brand's mark, written where Windows can read it; null where the platform
/// has no use for one.
Future<String?> noticeAppIcon() => platform.noticeIcon();

/// The application id notices are shown under: [name] itself where Windows takes it as one, which is the id the app's notices had
/// before, so the person's choice for them stays; else the letters, digits, dots, dashes and underscores of it.
String? noticeAppId(String name) {
  final kept = name.replaceAll(RegExp(r'[^A-Za-z0-9._-]'), '');
  if (kept.isEmpty) return null;
  return kept.length > 128 ? kept.substring(0, 128) : kept;
}

/// Calls [onChange] with [attended]'s value now and on each change, until the returned function is called.
VoidCallback followAttention(ValueListenable<bool> attended, void Function(bool attended) onChange) {
  void changed() => onChange(attended.value);
  attended.addListener(changed);
  changed();
  return () => attended.removeListener(changed);
}

/// A [Notifier] over caney's [AppNotifier]. A notice is shown whenever the host sends one, as the host decides when; its id is the
/// session's, so a newer one replaces it. Nothing is asked of the platform before the first notice or the person's click.
final class AppNotices implements Notifier {
  AppNotices(
    this._notifier, {
    VoidCallback Function(ValueListenable<bool> attended, void Function(bool attended) onChange)? watch,
    @visibleForTesting bool? asks,
  }) : _watch = watch ?? followAttention,
       _asks = asks ?? (kIsWeb || defaultTargetPlatform == TargetPlatform.macOS);

  final AppNotifier _notifier;
  final VoidCallback Function(ValueListenable<bool> attended, void Function(bool attended) onChange) _watch;
  final bool _asks;
  StreamSubscription<String>? _opened;
  bool _disposed = false;

  @override
  bool get asks => _asks;

  @override
  String? get problem => _notifier.lastProblem;

  @override
  Future<void> initialize(void Function(String sessionId) onOpen) async {
    await _opened?.cancel();
    if (_disposed) return;
    _opened = _notifier.opened.listen(onOpen);
  }

  @override
  Future<bool> requestPermission() async {
    if (_disposed) return false;
    return await _notifier.ask() == NotifyLeave.given;
  }

  @override
  VoidCallback watchAttention(ValueListenable<bool> attended, void Function(bool attended) onChange) => _watch(attended, onChange);

  @override
  Future<void> show({required String title, required String body, required String sessionId}) async {
    if (_disposed) return;
    final shown = await _notifier.show(AppNotice(id: sessionId, title: title, body: body));
    if (!shown && _notifier.lastProblem != null) debugPrint('a notification was not shown: ${_notifier.lastProblem}');
  }

  @override
  void withdraw(String sessionId) {
    if (!_disposed) _notifier.withdraw(sessionId);
  }

  @override
  void dispose() {
    if (_disposed) return;
    _disposed = true;
    unawaited(_opened?.cancel());
    _notifier.dispose();
  }
}
