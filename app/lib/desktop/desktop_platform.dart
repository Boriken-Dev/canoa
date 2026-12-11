/// What the desktop shell asks of the operating system: the app's window and its tray icon. The shell and the notifier decide
/// what to do and call this; [NativeDesktopPlatform] (`desktop_platform_native.dart`) is the one place that names the window and
/// tray plugins, and tests pass a fake that records the calls and plays the events.
abstract interface class DesktopPlatform {
  /// Prepares the window; the other window calls come after it.
  Future<void> initializeWindow();
  Future<void> setTitle(String title);

  /// Whether closing the window is reported to the listener instead of ending it.
  Future<void> setPreventClose(bool prevent);
  Future<void> show();
  Future<void> hide();
  Future<void> minimize();
  Future<void> restore();
  Future<void> focus();

  /// Ends the window, and with it the app.
  Future<void> destroy();
  Future<bool> isVisible();
  Future<bool> isMinimized();
  Future<bool> isFocused();

  /// Puts the icon (a file: an .ico on Windows, a PNG elsewhere) on the tray.
  Future<void> setTrayIcon(String path);
  Future<void> setTrayToolTip(String text);
  Future<void> setTrayMenu(List<TrayEntry> entries);
  Future<void> popUpTrayMenu();
  Future<void> destroyTray();

  void addListener(DesktopListener listener);
  void removeListener(DesktopListener listener);
}

/// One line of the tray's menu: [key] names what a click on it means; no key is a separator.
final class TrayEntry {
  const TrayEntry(this.key, this.label);
  const TrayEntry.separator() : key = null, label = null;

  final String? key;
  final String? label;
}

/// What happens to the window and the tray icon, each handler empty until a listener says what to do.
abstract class DesktopListener {
  void onWindowClose() {}
  void onWindowMinimize() {}
  void onWindowRestore() {}
  void onWindowFocus() {}
  void onWindowBlur() {}
  void onWindowShow() {}
  void onWindowHide() {}

  /// A press of the tray icon's primary button; the platform reports each click and no double click.
  void onTrayIconMouseDown() {}
  void onTrayIconRightMouseDown() {}

  /// A click on the tray menu's entry with this key.
  void onTrayMenuItemClick(String? key) {}
}
