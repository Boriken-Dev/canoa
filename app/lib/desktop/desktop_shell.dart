import 'package:caney/windows.dart' show MainWindow, MainWindowHandle;
import 'package:flutter/painting.dart' show Color;

import '../config/canoa_config.dart';
import '../l10n/app_text.dart';
import 'desktop_shell_stub.dart'
    if (dart.library.io) 'desktop_shell_io.dart' as platform;

/// The app's main window, its icon in the tray and its start at sign-in, on a desktop.
abstract interface class DesktopShell {
  /// Puts the icon in the tray and applies the choice about starting at sign-in. [onSettings] and [onHosting] open those dialogs,
  /// from the tray's menu.
  Future<void> initialize(
    CanoaConfig config, {
    required void Function() onSettings,
    void Function()? onHosting,
  });

  /// The main window this start makes; [background] starts with none on the screen, as the entry that starts the app at sign-in
  /// asks. Null where this is no desktop.
  MainWindow? mainWindow(CanoaConfig config, {required bool background});

  /// The running app's main window, which the shell brings forward and tells what closing does; null where the platform made it.
  set window(MainWindowHandle? window);

  /// What the app does last, however it is quit, to end what it started.
  set lastWork(Future<void> Function()? work);

  Future<void> update(CanoaConfig config);

  /// Brings the main window forward.
  Future<void> open();
  Future<void> dispose();

  /// Whether a tray icon is shown. Without one, closing the window minimizes it, since nothing could bring it back.
  bool get hasTray;

  /// Whether this is a desktop, with a window and a tray of the app's own.
  bool get isDesktop;

  /// Registers the app to start when this person signs in, or removes that. Returns null once the computer holds it, else why it
  /// does not, in words to show the person.
  Future<String?> setStartAtLogin(bool on);

  /// Says on the tray how many sessions wait for the person's answer.
  Future<void> showWaiting(int count);
}

/// A shell whose tray follows the look: its words and the colour of its icon.
abstract interface class TrayAppearance {
  /// Labels the tray's menu and tooltip with [text] and draws its icon in [accent]; the same call again changes nothing.
  Future<void> applyAppearance({required AppText text, required Color accent});
}

DesktopShell createDesktopShell() => platform.createDesktopShell();

/// Ends this process at once, with nothing shown: what a start does that handed its words to the running app.
Never endStart() => platform.endStart();
