import 'package:caney/windows.dart' show MainWindow, MainWindowHandle;

import '../config/canoa_config.dart';
import 'desktop_shell.dart';

DesktopShell createDesktopShell() => _NoShell();

Never endStart() => throw UnsupportedError('a page has no process to end');

class _NoShell implements DesktopShell {
  @override
  Future<void> initialize(CanoaConfig config, {required void Function() onSettings, void Function()? onHosting}) async {}
  @override
  MainWindow? mainWindow(CanoaConfig config, {required bool background}) => null;
  @override
  set window(MainWindowHandle? window) {}
  @override
  set lastWork(Future<void> Function()? work) {}
  @override
  Future<void> update(CanoaConfig config) async {}
  @override
  Future<void> open() async {}
  @override
  Future<void> dispose() async {}
  @override
  bool get hasTray => false;
  @override
  bool get isDesktop => false;
  @override
  Future<String?> setStartAtLogin(bool on) async => 'This app has no computer to register with.';
  @override
  Future<void> showWaiting(int count) async {}
}
