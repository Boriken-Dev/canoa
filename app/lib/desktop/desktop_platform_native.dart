import 'package:tray_manager/tray_manager.dart';
import 'package:window_manager/window_manager.dart';

import 'desktop_platform.dart';

/// The window and tray plugins' answer to [DesktopPlatform]: each call is one call of theirs, and their events go to the
/// listeners added here.
final class NativeDesktopPlatform implements DesktopPlatform {
  final Map<DesktopListener, _Adapter> _adapters = {};

  @override
  Future<void> initializeWindow() => windowManager.ensureInitialized();

  @override
  Future<void> setTitle(String title) => windowManager.setTitle(title);

  @override
  Future<void> setPreventClose(bool prevent) => windowManager.setPreventClose(prevent);

  @override
  Future<void> show() => windowManager.show();

  @override
  Future<void> hide() => windowManager.hide();

  @override
  Future<void> minimize() => windowManager.minimize();

  @override
  Future<void> restore() => windowManager.restore();

  @override
  Future<void> focus() => windowManager.focus();

  @override
  Future<void> destroy() => windowManager.destroy();

  @override
  Future<bool> isVisible() => windowManager.isVisible();

  @override
  Future<bool> isMinimized() => windowManager.isMinimized();

  @override
  Future<bool> isFocused() => windowManager.isFocused();

  @override
  Future<void> setTrayIcon(String path) => trayManager.setIcon(path);

  @override
  Future<void> setTrayToolTip(String text) => trayManager.setToolTip(text);

  @override
  Future<void> setTrayMenu(List<TrayEntry> entries) => trayManager.setContextMenu(Menu(items: [
    for (final entry in entries)
      if (entry.key == null) MenuItem.separator() else MenuItem(key: entry.key, label: entry.label),
  ]));

  @override
  Future<void> popUpTrayMenu() => trayManager.popUpContextMenu();

  @override
  Future<void> destroyTray() => trayManager.destroy();

  @override
  void addListener(DesktopListener listener) {
    if (_adapters.containsKey(listener)) return;
    final adapter = _adapters[listener] = _Adapter(listener);
    windowManager.addListener(adapter);
    trayManager.addListener(adapter);
  }

  @override
  void removeListener(DesktopListener listener) {
    final adapter = _adapters.remove(listener);
    if (adapter == null) return;
    windowManager.removeListener(adapter);
    trayManager.removeListener(adapter);
  }
}

class _Adapter with WindowListener, TrayListener {
  _Adapter(this._to);

  final DesktopListener _to;

  @override
  void onWindowClose() => _to.onWindowClose();

  @override
  void onWindowMinimize() => _to.onWindowMinimize();

  @override
  void onWindowRestore() => _to.onWindowRestore();

  @override
  void onWindowFocus() => _to.onWindowFocus();

  @override
  void onWindowBlur() => _to.onWindowBlur();

  @override
  void onWindowEvent(String eventName) {
    if (eventName == 'show') _to.onWindowShow();
    if (eventName == 'hide') _to.onWindowHide();
  }

  @override
  void onTrayIconMouseDown() => _to.onTrayIconMouseDown();

  @override
  void onTrayIconRightMouseDown() => _to.onTrayIconRightMouseDown();

  @override
  void onTrayMenuItemClick(MenuItem menuItem) => _to.onTrayMenuItemClick(menuItem.key);
}
