// The window and tray decisions, against a fake desktop platform that records what the shell asks and plays what the
// system would report: what closing does with and without a tray, what a double click is, and that quitting ends what the app
// started before the window goes. The native sides themselves run in integration_test/desktop_test.dart.
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/desktop/desktop_shell_io.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/fake_desktop.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  var now = DateTime(2026);
  late FakeDesktop desktop;
  late List<String> calls;

  setUp(() {
    desktop = FakeDesktop();
    calls = desktop.calls;
  });

  Future<TrayShell> started({
    bool hasTray = true,
    CanoaConfig config = const CanoaConfig(),
    void Function()? onHosting,
  }) async {
    final shell = TrayShell(trayAvailable: () async => hasTray, desktop: true, clock: () => now, platform: desktop);
    await shell.initialize(config, onSettings: () {}, onHosting: onHosting);
    addTearDown(shell.dispose);
    calls.clear();
    return shell;
  }

  test('closing the window puts it in the tray, and nothing ends', () async {
    final shell = await started();
    await desktop.saysWindowClose();
    expect(calls, ['window.hide']);
    await shell.dispose();
  });

  test('with no tray to come back from, closing minimizes instead of hiding', () async {
    final shell = await started(hasTray: false);
    expect(shell.hasTray, isFalse);
    await desktop.saysWindowClose();
    expect(calls, ['window.minimize']);
    await shell.dispose();
  });

  test('starting hidden goes to the tray, or to the taskbar with no tray', () async {
    for (final (hasTray, expected) in [(true, 'window.hide'), (false, 'window.minimize')]) {
      desktop = FakeDesktop();
      calls = desktop.calls;
      final shell = TrayShell(trayAvailable: () async => hasTray, desktop: true, platform: desktop);
      await shell.initialize(const CanoaConfig(startHidden: true), onSettings: () {});
      expect(calls.where((call) => call == 'window.hide' || call == 'window.minimize'), [expected]);
      expect(calls.any((call) => call.startsWith('tray.')), hasTray);
      await shell.dispose();
    }
  });

  test('two clicks on the icon within a double click open the window; one, or two far apart, do not', () async {
    final shell = await started();
    await desktop.saysTrayIconMouseDown();
    expect(calls, isEmpty);
    now = now.add(const Duration(milliseconds: 700));
    await desktop.saysTrayIconMouseDown();
    expect(calls, isEmpty, reason: 'too far apart');
    now = now.add(const Duration(milliseconds: 300));
    await desktop.saysTrayIconMouseDown();
    expect(calls, ['window.show', 'window.restore', 'window.focus']);
    await shell.dispose();
  });

  test('the menu opens the chat, and Hosting opens the window first', () async {
    var hosting = 0;
    final shell = await started(onHosting: () => hosting++);
    final menu = shell.menu!.map((item) => item.key).toList();
    expect(menu, ['open', 'hosting', 'settings', 'hide', null, 'quit']);
    await desktop.saysTrayMenuItemClick('hosting');
    expect(calls, ['window.show', 'window.restore', 'window.focus']);
    expect(hosting, 1);
    await shell.dispose();
  });

  test('quitting ends what the app started before the window goes, even when that fails', () async {
    final shell = await started();
    final order = <String>[];
    shell.beforeQuit = () async {
      order.add('ending');
      await Future<void>.delayed(const Duration(milliseconds: 10));
      order.add('ended');
      throw StateError('an agent would not end');
    };
    await expectLater(shell.quit(), throwsStateError);
    expect(order, ['ending', 'ended']);
    expect(calls.last, 'window.destroy');
    await desktop.saysWindowClose();
    expect(calls.where((call) => call == 'window.hide'), isEmpty, reason: 'a quitting window is not hidden');
  });
}
