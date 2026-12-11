import 'dart:async';

import 'package:tray_manager/tray_manager.dart' as tray;
import 'package:window_manager/window_manager.dart' as win;

import 'desktop_platform.dart';

/// The window and tray plugins' answer to [DesktopPlatform], written against their native API (nativeapi): the app's one window
/// and one tray icon, and the events of both sent to the listeners added here.
final class NativeDesktopPlatform implements DesktopPlatform {
  final List<DesktopListener> _listeners = [];

  win.Window? _window;
  win.ListenerId? _windowEvents;
  bool _preventClose = false, _destroying = false;

  tray.TrayIcon? _tray;
  tray.ListenerId? _trayEvents;
  tray.Image? _icon;
  _MenuHandles? _menu;

  /// The app's own window, which every call addresses. It is looked for once, when the shell starts: that is before the app opens
  /// a pop-out, so the app has one window then, and nativeapi's current window is it even when it is hidden or another program
  /// is in front. Afterwards "current" would mean whichever window is active, so it is never asked again.
  win.Window? _find() {
    final found = _window;
    if (found != null && _windowEvents == null && (_listeners.isNotEmpty || _preventClose)) {
      _windowEvents = found.addListener(_onWindowEvent);
    }
    return found;
  }

  win.Window? _findMain() {
    final manager = win.WindowManager.instance;
    final current = manager.getCurrent();
    if (current != null) return current;
    final all = manager.getAll();
    return all.length == 1 ? all.single : null;
  }

  void _tell(void Function(DesktopListener listener) tell) {
    for (final listener in List.of(_listeners)) {
      tell(listener);
    }
  }

  void _onWindowEvent(win.WindowEvent event) {
    switch (event) {
      case win.WindowCloseRequestedEvent(:final request):
        final destroying = _destroying;
        _destroying = false;
        if (destroying) return;
        if (_preventClose) request.cancel();
        _tell((l) => l.onWindowClose());
      case win.WindowMinimizedEvent():
        _tell((l) => l.onWindowMinimize());
      case win.WindowRestoredEvent():
        _tell((l) => l.onWindowRestore());
      case win.WindowFocusedEvent():
        _tell((l) => l.onWindowFocus());
      case win.WindowBlurredEvent():
        _tell((l) => l.onWindowBlur());
      default:
        break;
    }
  }

  @override
  Future<void> initializeWindow() async {
    _window ??= _findMain();
    _find();
  }

  @override
  Future<void> setTitle(String title) async => _find()?.title = title;

  @override
  Future<void> setPreventClose(bool prevent) async {
    _preventClose = prevent;
    _find();
  }

  @override
  Future<void> show() async {
    final window = _find();
    if (window == null) return;
    final was = window.isVisible;
    if (window.isMinimized) window.restore();
    window.show();
    // nativeapi has no show or hide event; the shell's listeners hear these from here.
    if (!was && window.isVisible) _tell((l) => l.onWindowShow());
  }

  @override
  Future<void> hide() async {
    final window = _find();
    if (window == null) return;
    // macOS reports a minimized window as not visible.
    final was = window.isVisible || window.isMinimized;
    window.hide();
    if (was && !window.isVisible) _tell((l) => l.onWindowHide());
  }

  @override
  Future<void> minimize() async => _find()?.minimize();

  @override
  Future<void> restore() async => _find()?.restore();

  @override
  Future<void> focus() async => _find()?.focus();

  @override
  Future<void> destroy() async {
    _destroying = true;
    final window = _find();
    if (window == null || !win.Window.isCloseSupported() || !window.close()) _destroying = false;
  }

  @override
  Future<bool> isVisible() async => _find()?.isVisible ?? false;

  @override
  Future<bool> isMinimized() async => _find()?.isMinimized ?? false;

  @override
  Future<bool> isFocused() async => _find()?.isFocused ?? false;

  tray.TrayIcon get _trayIcon {
    final existing = _tray;
    if (existing != null) return existing;
    final made = tray.TrayIcon.create();
    if (made == null) throw StateError('Unable to create the tray icon');
    made.setVisible(true);
    _trayEvents = made.addListener(_onTrayEvent);
    return _tray = made;
  }

  void _onTrayEvent(tray.TrayIconEvent event) {
    switch (event) {
      case tray.TrayIconClickedEvent():
        _tell((l) => l.onTrayIconMouseDown());
      case tray.TrayIconRightClickedEvent():
        _tell((l) => l.onTrayIconRightMouseDown());
      default:
        break;
    }
  }

  @override
  Future<void> setTrayIcon(String path) async {
    final image = tray.Image.fromFile(path);
    if (image == null) throw ArgumentError.value(path, 'path', 'Unable to load the tray icon');
    _trayIcon
      ..icon = image
      ..setVisible(true);
    _icon?.dispose();
    _icon = image;
  }

  @override
  Future<void> setTrayToolTip(String text) async => _trayIcon.setTooltip(text);

  @override
  Future<void> setTrayMenu(List<TrayEntry> entries) async {
    final handles = _MenuHandles(entries, (key) => _tell((l) => l.onTrayMenuItemClick(key)));
    final icon = _trayIcon;
    icon.setContextMenu(handles.menu);
    // A Linux panel shows the exported menu itself, which the native default (no trigger) does not export.
    icon.setContextMenuTrigger(tray.ContextMenuTrigger.rightClicked);
    // The old menu may be the one whose item is calling this.
    final old = _menu;
    if (old != null) Timer.run(old.dispose);
    _menu = handles;
  }

  @override
  Future<void> popUpTrayMenu() async => _trayIcon.openContextMenu();

  @override
  Future<void> destroyTray() async {
    final events = _trayEvents;
    if (events != null) _tray?.removeListener(events);
    _trayEvents = null;
    _menu?.dispose();
    _menu = null;
    _icon?.dispose();
    _icon = null;
    _tray?.dispose();
    _tray = null;
  }

  @override
  void addListener(DesktopListener listener) {
    if (_listeners.contains(listener)) return;
    _listeners.add(listener);
    _find();
  }

  @override
  void removeListener(DesktopListener listener) {
    _listeners.remove(listener);
    final events = _windowEvents;
    if (_listeners.isEmpty && !_preventClose && events != null) {
      _window?.removeListener(events);
      _windowEvents = null;
    }
  }
}

/// A tray menu as the native objects that draw it.
final class _MenuHandles {
  _MenuHandles(List<TrayEntry> entries, void Function(String? key) clicked) {
    final made = tray.Menu.create();
    if (made == null) throw StateError('Unable to create the tray menu');
    menu = made;
    for (final entry in entries) {
      if (entry.key == null) {
        made.addSeparator();
        continue;
      }
      final item = tray.MenuItem.createWithLabelAndType(entry.label ?? '', tray.MenuItemType.normal);
      if (item == null) throw StateError('Unable to create the menu item ${entry.label}');
      _items.add((item, item.addListener((event) {
        if (event is tray.MenuItemClickedEvent) clicked(entry.key);
      })));
      made.addItem(item);
    }
  }

  late final tray.Menu menu;
  final List<(tray.MenuItem, tray.ListenerId)> _items = [];

  void dispose() {
    for (final (item, listener) in _items) {
      item.removeListener(listener);
      item.dispose();
    }
    _items.clear();
    menu.dispose();
  }
}
