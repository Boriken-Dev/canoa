// The window and tray decisions, against caney's stand-in tray and a main window that records what the shell asks: what the
// window is made with, what closing does, what each line of the menu and a click on the icon do, and what is done last. The
// native sides run in integration_test/desktop_test.dart; closing, minimising and quitting are caney's own.
import 'dart:ui' as ui;

import 'package:canoa/brand.dart';
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/desktop/desktop_shell_io.dart';
import 'package:canoa/l10n/app_text.dart';
import 'package:canoa/theme/look.dart';
import 'package:caney/appearance.dart' show WordPack;
import 'package:caney/testing.dart' show TestTray;
import 'package:caney/tray.dart' show TrayLook, TrayState;
import 'package:caney/windows.dart' show MainClosing, MainWindowHandle;
import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';

final class _Window implements MainWindowHandle {
  final List<String> calls = [];

  @override
  final ValueNotifier<bool> shown = ValueNotifier(true);

  @override
  MainClosing closing = MainClosing.quits;

  @override
  bool minimizeHides = false;

  @override
  String title = Brand.name;

  @override
  void setTitle(String title) => this.title = title;

  @override
  void show() => calls.add('show');

  @override
  void hide() => calls.add('hide');

  @override
  void minimize() => calls.add('minimize');

  @override
  Future<bool> raise({String? token}) async {
    calls.add('raise');
    return true;
  }
}

/// The colours of the solid pixels of the icon [look] paints.
Future<List<int>> _painted(TrayLook look) async {
  final recorder = ui.PictureRecorder();
  look.paint(ui.Canvas(recorder), const ui.Size.square(32), ui.Brightness.light);
  final picture = recorder.endRecording();
  final image = await picture.toImage(32, 32);
  final data = (await image.toByteData())!.buffer.asUint8List();
  final colours = <int>{};
  for (var at = 0; at < data.length; at += 4) {
    if (data[at + 3] == 255) colours.add((data[at] << 16) | (data[at + 1] << 8) | data[at + 2]);
  }
  image.dispose();
  picture.dispose();
  return colours.toList();
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  late TestTray system;

  setUp(() => system = TestTray());
  tearDown(() => system.dispose());

  Future<(TrayShell, _Window)> started({
    CanoaConfig config = const CanoaConfig(),
    void Function()? onSettings,
    void Function()? onHosting,
  }) async {
    final shell = TrayShell(desktop: true);
    final window = _Window();
    await shell.initialize(config, onSettings: onSettings ?? () {}, onHosting: onHosting);
    shell.window = window;
    await shell.shown;
    addTearDown(shell.dispose);
    return (shell, window);
  }

  test('the main window is made with what the person chose', () {
    final shell = TrayShell(desktop: true);
    final usual = shell.mainWindow(const CanoaConfig(), background: false)!;
    expect(usual.size, TrayShell.size);
    expect(usual.startShown, isTrue);
    expect(usual.closing, MainClosing.hides);
    expect(usual.minimizeHides, isFalse);

    final chosen = shell.mainWindow(
      const CanoaConfig(startHidden: true, closeToTray: false, minimizeToTray: true),
      background: false,
    )!;
    expect(chosen.startShown, isFalse);
    expect(chosen.closing, MainClosing.quits);
    expect(chosen.minimizeHides, isTrue);
  });

  test("sign-in's start asks for no window, whatever the person chose for one they make", () {
    final window = TrayShell(desktop: true).mainWindow(const CanoaConfig(), background: true)!;
    expect(window.startShown, isFalse);
  });

  test('the window takes what closing and minimising do, and what the person changes them to', () async {
    final (shell, window) = await started(config: const CanoaConfig(minimizeToTray: true));
    expect(window.closing, MainClosing.hides);
    expect(window.minimizeHides, isTrue);
    await shell.update(const CanoaConfig(closeToTray: false));
    expect(window.closing, MainClosing.quits);
    expect(window.minimizeHides, isFalse);
    expect(window.calls, isEmpty, reason: 'nothing is shown or hidden by a choice');
  });

  test('a click on the icon brings the window forward', () async {
    final (shell, window) = await started();
    expect(shell.hasTray, isTrue);
    system.click();
    await pumpEventQueue();
    expect(window.calls, ['raise']);
  });

  test('the menu opens the chat, and Settings and Hosting open the window first', () async {
    final order = <String>[];
    late _Window window;
    final (_, made) = await started(
      onSettings: () => order.add('settings after ${window.calls}'),
      onHosting: () => order.add('hosting after ${window.calls}'),
    );
    window = made;
    final lines = system.openMenu().lines;
    expect(lines, ['Open Canoa', 'Hosting…', 'Settings…', 'Hide to tray', '-', 'Exit Canoa']);
    for (final label in lines.take(4)) {
      window.calls.clear();
      system.openMenu().choose(label);
      await pumpEventQueue();
      expect(window.calls, [label == 'Hide to tray' ? 'hide' : 'raise'], reason: label);
    }
    expect(order, ['hosting after [raise]', 'settings after [raise]']);
  });

  testWidgets("the icon is the mark in the default look's accent until a look gives its own", (tester) async {
    await tester.runAsync(() async {
      final (shell, _) = await started();
      final accent = canoaLook.side(ui.Brightness.dark).tokens.accent;
      expect(await _painted(system.look!), [accent.toARGB32() & 0xFFFFFF]);
      await shell.applyAppearance(text: AppText.english, accent: const ui.Color(0xFFC0392B));
      expect(await _painted(system.look!), [0xC0392B]);
      final drawn = system.look;
      await shell.applyAppearance(text: AppText.english, accent: const ui.Color(0xFFC0392B));
      expect(system.look, same(drawn), reason: 'the same again changes nothing');
    });
  });

  test("the menu and tooltip take the look's words, in its language, and say who waits", () async {
    final (shell, _) = await started();
    expect(system.look!.tooltip, Brand.shortName);
    const pack = WordPack(strings: {'es': {'tray.hosting': 'Anfitrión…'}, 'en': {'tray.settings': 'Preferences…'}}, defaultLanguage: 'en');
    await shell.applyAppearance(text: AppText(language: 'es', look: pack), accent: canoaLook.side(ui.Brightness.dark).tokens.accent);
    expect(system.openMenu().lines, ['Abrir ${Brand.name}', 'Anfitrión…', 'Preferences…', 'Ocultar en la bandeja', '-', 'Salir de ${Brand.name}']);
    await shell.showWaiting(2);
    expect(system.openMenu().lines.first, 'Abrir ${Brand.name} (2 esperan por ti)');
    expect(system.look!.tooltip, '${Brand.shortName}: 2 esperan por ti');
  });

  test('with no tray the shell says so, and asks the window for nothing', () async {
    system.state = TrayState.noTray;
    final (shell, window) = await started();
    expect(shell.hasTray, isFalse);
    expect(window.calls, isEmpty);
  });

  test('a shell that is disposed of takes its icon away', () async {
    final (shell, _) = await started();
    expect(system.there, isTrue);
    await shell.dispose();
    expect(system.there, isFalse);
    expect(shell.hasTray, isFalse);
  });

  test("the window's last work is what the app set, and nothing once it is taken back", () async {
    final shell = TrayShell(desktop: true);
    final window = shell.mainWindow(const CanoaConfig(), background: false)!;
    var done = 0;
    shell.lastWork = () async => done++;
    await window.lastWork!();
    expect(done, 1);
    shell.lastWork = null;
    await window.lastWork!();
    expect(done, 1);
  });

  test('where there is no desktop there is no window to make and no icon', () async {
    final shell = TrayShell(desktop: false);
    expect(shell.mainWindow(const CanoaConfig(), background: false), isNull);
    await shell.initialize(const CanoaConfig(), onSettings: () {});
    await shell.shown;
    expect(system.there, isFalse);
  });
}
