import 'dart:async';
import 'dart:io';

import 'package:caney/tray.dart' show AppTray, TrayItem, TrayLook, TrayState;
import 'package:caney/windows.dart' show MainClosing, MainWindow, MainWindowHandle, quitApp;
import 'package:flutter/foundation.dart';
import 'package:flutter/painting.dart' show Color, Size;

import '../brand.dart';
import '../config/canoa_config.dart';
import '../l10n/app_text.dart';
import '../theme/canoa_mark.dart';
import '../theme/look.dart';
import 'desktop_shell.dart';
import 'login_start.dart';

DesktopShell createDesktopShell() => TrayShell();

Never endStart() => exit(0);

/// The main window and the tray icon. A click on the icon opens the chat; a Linux panel that tells no click has the menu's Open.
class TrayShell implements DesktopShell, TrayAppearance {
  TrayShell({@visibleForTesting bool? desktop, @visibleForTesting this._loginStart})
    : _desktop = desktop ?? (Platform.isWindows || Platform.isMacOS || Platform.isLinux);

  /// The size the main window opens at.
  static const Size size = Size(1280, 720);

  final bool _desktop;
  final LoginStart? _loginStart;
  AppText _text = AppText.english;

  /// Until the look's own accent arrives: the default look's, in the variant that shows on a light and a dark tray alike.
  Color _accent = canoaLook.dark.tokens.accent;
  CanoaConfig config = const CanoaConfig();
  void Function()? onSettings, onHosting;
  bool ready = false;
  AppTray? _tray;
  Future<void>? _showing;
  MainWindowHandle? _window;

  /// What [lastWork] was last set to.
  Future<void> Function()? ending;

  /// Done once it is known whether the person has the icon.
  @visibleForTesting
  Future<void> get shown => _showing ?? Future.value();

  @override
  bool get isDesktop => _desktop;

  @override
  bool get hasTray => _tray?.state.value == TrayState.shown;

  @override
  MainWindow? mainWindow(CanoaConfig settings, {required bool background}) => !_desktop
      ? null
      : MainWindow(
          size: size,
          title: Brand.name,
          // Sign-in's own entry asks for no window, whatever the person chose for a start they made themselves.
          startShown: !(settings.startHidden || background),
          closing: _closing(settings),
          minimizeHides: settings.minimizeToTray,
          lastWork: () async => await ending?.call(),
        );

  static MainClosing _closing(CanoaConfig settings) => settings.closeToTray ? MainClosing.hides : MainClosing.quits;

  @override
  set window(MainWindowHandle? window) {
    _window = window;
    _applyWindow();
  }

  void _applyWindow() {
    _window
      ?..closing = _closing(config)
      ..minimizeHides = config.minimizeToTray;
  }

  @override
  set lastWork(Future<void> Function()? work) => ending = work;

  @override
  Future<void> initialize(CanoaConfig settings, {required void Function() onSettings, void Function()? onHosting}) async {
    config = settings;
    this.onSettings = onSettings;
    this.onHosting = onHosting;
    if (!_desktop) return;
    ready = true;
    // Not waited for: the window does not wait for the tray.
    _showing = AppTray.show(look: _look(), menu: _menu, onOpen: () => unawaited(open())).then((tray) async {
      if (!ready) return tray.remove();
      _tray = tray;
      // The look or the count may have changed meanwhile.
      tray.update(_look());
    });
    await _applyLoginStart(config);
  }

  /// The tray's menu, whose first item says how many sessions wait for the person.
  List<TrayItem> _menu() => [
    TrayItem(waiting == 0 ? _text('tray.open') : _text('tray.open_waiting', {'count': waiting}), onPressed: () => unawaited(open())),
    TrayItem(_text('tray.hosting'), onPressed: () => unawaited(open().then((_) => onHosting?.call()))),
    TrayItem(_text('tray.settings'), onPressed: () => unawaited(open().then((_) => onSettings?.call()))),
    TrayItem(_text('tray.hide'), onPressed: () => _window?.hide()),
    const TrayItem.divider(),
    // quitApp itself, by which caney knows the line that stays on while the app does its last work.
    TrayItem(_text('tray.quit'), onPressed: quitApp),
  ];

  /// The mark in the look's accent, and what the icon says when pointed at.
  TrayLook _look() {
    final accent = _accent;
    return TrayLook(
      tooltip: waiting == 0 ? _text('tray.tooltip') : _text('tray.tooltip_waiting', {'count': waiting}),
      paint: (canvas, size, bar) => CanoaMarkPainter(accent).paint(canvas, size),
    );
  }

  @override
  Future<void> applyAppearance({required AppText text, required Color accent}) async {
    if (text == _text && accent == _accent) return;
    _text = text;
    _accent = accent;
    _tray?.update(_look());
  }

  /// How many sessions the tray last said wait for the person.
  @visibleForTesting
  int waiting = 0;

  @override
  Future<void> showWaiting(int count) async {
    if (count == waiting) return;
    waiting = count;
    _tray?.update(_look());
  }

  @override
  Future<void> update(CanoaConfig settings) async {
    final before = config.startAtLogin;
    config = settings;
    _applyWindow();
    if (ready && settings.startAtLogin != before) await _applyLoginStart(settings);
  }

  /// Makes the computer hold what the person chose; nothing is registered until the first run or the person chose.
  Future<void> _applyLoginStart(CanoaConfig settings) async {
    final chosen = settings.startAtLogin;
    if (chosen != null) await setStartAtLogin(chosen);
  }

  @override
  Future<String?> setStartAtLogin(bool on) async {
    if (!_desktop) return 'This is not a desktop window.';
    final entry = _loginStart ?? systemLoginStart();
    if (entry == null) return 'This computer has no place to register a start at sign-in.';
    try {
      return await entry.set(on);
    } on Object catch (error) {
      return '$error';
    }
  }

  @override
  Future<void> open() async => await _window?.raise();

  @override
  Future<void> dispose() async {
    if (!ready) return;
    ready = false;
    await _tray?.remove();
    _tray = null;
  }
}
