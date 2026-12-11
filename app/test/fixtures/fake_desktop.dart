import 'package:canoa/desktop/desktop_platform.dart';

/// A [DesktopPlatform] with no window or tray behind it: [calls] records what the shell asked, and the `says...` methods play
/// what the operating system would report.
final class FakeDesktop implements DesktopPlatform {
  /// `window.hide`, `tray.setIcon` and so on, in the order asked; the questions about the window are not recorded.
  final List<String> calls = [];
  final List<String> icons = [];
  final List<String> toolTips = [];
  List<TrayEntry>? menu;
  bool visible = true, minimized = false, focused = true;
  final List<DesktopListener> _listeners = [];

  void _did(String call) => calls.add(call);

  void _each(void Function(DesktopListener listener) tell) {
    for (final listener in [..._listeners]) {
      tell(listener);
    }
  }

  /// The person closes the window, or the like.
  Future<void> saysWindowClose() => _says((l) => l.onWindowClose());
  Future<void> saysTrayIconMouseDown() => _says((l) => l.onTrayIconMouseDown());
  Future<void> saysTrayMenuItemClick(String? key) => _says((l) => l.onTrayMenuItemClick(key));

  /// Tells the listeners, then lets what they started without waiting for it run.
  Future<void> _says(void Function(DesktopListener listener) tell) async {
    _each(tell);
    await Future<void>.delayed(Duration.zero);
  }

  @override
  Future<void> initializeWindow() async => _did('window.initialize');

  @override
  Future<void> setTitle(String title) async => _did('window.setTitle');

  @override
  Future<void> setPreventClose(bool prevent) async => _did('window.setPreventClose');

  @override
  Future<void> show() async => _did('window.show');

  @override
  Future<void> hide() async => _did('window.hide');

  @override
  Future<void> minimize() async => _did('window.minimize');

  @override
  Future<void> restore() async => _did('window.restore');

  @override
  Future<void> focus() async => _did('window.focus');

  @override
  Future<void> destroy() async => _did('window.destroy');

  @override
  Future<bool> isVisible() async => visible;

  @override
  Future<bool> isMinimized() async => minimized;

  @override
  Future<bool> isFocused() async => focused;

  @override
  Future<void> setTrayIcon(String path) async {
    _did('tray.setIcon');
    icons.add(path);
  }

  @override
  Future<void> setTrayToolTip(String text) async {
    _did('tray.setToolTip');
    toolTips.add(text);
  }

  @override
  Future<void> setTrayMenu(List<TrayEntry> entries) async {
    _did('tray.setMenu');
    menu = entries;
  }

  @override
  Future<void> popUpTrayMenu() async => _did('tray.popUpMenu');

  @override
  Future<void> destroyTray() async => _did('tray.destroy');

  @override
  void addListener(DesktopListener listener) => _listeners.add(listener);

  @override
  void removeListener(DesktopListener listener) => _listeners.remove(listener);
}
