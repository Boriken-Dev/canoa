// A settings form in the built app: Telemetry's Add exporter, drawn by guatiao's widgets over the one library the app carries, filled in,
// refused where a number is outside its limits, and saved to the canoa.cfg the host of the app keeps.
//
//   CANOA_CONFIG=DIR/canoa.cfg AGENTIC_PEER_HOME=DIR/home flutter test integration_test/settings_form_test.dart -d windows   (or -d linux)
//
// DIR is a new empty directory. The run also says which libraries the process loaded: `canoa_ffi` beside the executable carries
// guatiao's functions with the host's, and no library of guatiao's own is shipped in the built folder or loaded.
// CANOA_TEST_FORM_CONTROL=1 expects what the form cannot have written, and has to fail.
import 'dart:convert';
import 'dart:io';

import 'package:canoa/desktop/registration.dart' show registersWithComputer;
import 'package:canoa/forms/guatiao_library.dart';
import 'package:canoa/main.dart' as app;
import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart' show FilledButton, Offset;
import 'package:flutter/widgets.dart' show Key, Text, ValueKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';

import '../test/fixtures/host_sandbox.dart';

/// The names of the libraries the process has loaded, as the system lists them.
Future<List<String>> _loaded() async {
  final ran = Platform.isWindows
      ? await Process.run('powershell', ['-NoProfile', '-NonInteractive', '-Command', '(Get-Process -Id $pid).Modules | ForEach-Object { \$_.ModuleName }'])
      : await Process.run('sh', ['-c', "awk '{print \$6}' /proc/$pid/maps | sort -u"]);
  return const LineSplitter().convert(ran.stdout as String).map((line) => line.trim().split(RegExp(r'[\\/]')).last).where((line) => line.isNotEmpty).toList();
}

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  final environment = Platform.environment;
  final cfg = environment['CANOA_CONFIG'];
  final home = environment['AGENTIC_PEER_HOME'];
  final skip = cfg == null || home == null ? 'CANOA_CONFIG and AGENTIC_PEER_HOME name a new empty folder\'s files' : null;

  testWidgets('a form of Settings is drawn, filled in and saved in the built app', skip: skip != null, (tester) async {
    expect(environment['CANOA_HOST'], isNull, reason: 'the app hosts itself, as it does for a person');
    final built = File(Platform.resolvedExecutable).parent;
    final names = built.listSync().map((entry) => entry.uri.pathSegments.where((part) => part.isNotEmpty).last.toLowerCase()).toList();
    final library = Platform.isWindows ? 'canoa_ffi.dll' : (Platform.isMacOS ? 'libcanoa_ffi.dylib' : 'libcanoa_ffi.so');
    final libs = Platform.isLinux ? Directory('${built.path}/lib') : built;
    expect(File('${libs.path}${Platform.pathSeparator}$library').existsSync(), isTrue, reason: 'the one library beside the program');
    final shipped = [
      for (final entry in built.listSync(recursive: true))
        if (RegExp(r'guatiao.*\.(dll|so|dylib)$', caseSensitive: false).hasMatch(entry.path)) entry.path,
    ];
    expect(shipped, isEmpty, reason: 'no library of guatiao\'s own is shipped');
    debugPrint('built folder: ${names.where((name) => name.endsWith('.dll') || name.endsWith('.so')).toList()}');

    final dir = File(cfg!).parent;
    final sandbox = await HostSandbox.start(
      prefix: 'canoa-settings-form-sandbox-',
      inProcess: true,
      overrides: {'CANOA_CONFIG': cfg, 'AGENTIC_PEER_HOME': home!},
    );
    addTearDown(sandbox.close);
    final file = File(cfg);
    await dir.create(recursive: true);
    await file.writeAsString('# a canoa.cfg with no entries: the form adds one\n');

    Future<void> until(bool Function() done, String what) async {
      final deadline = DateTime.now().add(const Duration(seconds: 40));
      while (!done()) {
        if (DateTime.now().isAfter(deadline)) fail('timed out waiting for $what');
        await tester.pump(const Duration(milliseconds: 100));
      }
    }

    // The browsers and the sign-in keep the app the person installed.
    registersWithComputer = false;
    await app.main(const []);
    await until(() => File('$home/host.holder').existsSync(), 'the app to take its home');
    await tester.pump(const Duration(seconds: 1));
    await tester.tap(find.byKey(const ValueKey('section settings')));
    await until(() => find.byKey(const Key('settings-nav-telemetry')).evaluate().isNotEmpty, 'Settings');
    await tester.tap(find.byKey(const Key('settings-nav-telemetry')));
    await until(() => find.byKey(const Key('telemetry-section')).evaluate().isNotEmpty, 'the Telemetry page');
    // The button is there at once and works once the host has said what it can export to.
    bool addEnabled() => find.byKey(const Key('telemetry-add')).evaluate().isNotEmpty && tester.widget<FilledButton>(find.byKey(const Key('telemetry-add'))).onPressed != null;
    await until(addEnabled, 'the exporter button');
    // The page is longer than the window: it is dragged up until the button is in it, as a person scrolls.
    final window = tester.view.physicalSize.height / tester.view.devicePixelRatio;
    for (var drags = 0; tester.getCenter(find.byKey(const Key('telemetry-add'))).dy > window - 80; drags++) {
      if (drags > 40) fail('the page did not scroll to the button: it is at ${tester.getCenter(find.byKey(const Key('telemetry-add')))} in a window ${window.round()} high');
      await tester.dragFrom(Offset(window * 1.2, window / 2), const Offset(0, -300));
      await tester.pump(const Duration(milliseconds: 100));
    }
    await tester.tap(find.byKey(const Key('telemetry-add')));
    await until(() => find.byKey(const Key('telemetry-new-name')).evaluate().isNotEmpty, 'the dialog');
    // The form is guatiao's, drawn once its functions were found: in the library the app carries.
    await until(() => find.byKey(const Key('form-field-keep_days')).evaluate().isNotEmpty, 'the form to be drawn');
    expect(guatiaoIsReady, isTrue);

    await tester.enterText(find.byKey(const Key('telemetry-new-name')), 'ana-files');
    await tester.enterText(find.byKey(const Key('form-field-keep_days')), '0');
    await tester.tap(find.byKey(const Key('telemetry-new-add')));
    await tester.pump(const Duration(milliseconds: 500));
    expect(find.byKey(const Key('form-problem-keep_days')), findsOneWidget, reason: '0 days is refused at the field');
    final refusal = tester.widget<Text>(find.byKey(const Key('form-problem-keep_days'))).data;
    debugPrint('0 days: $refusal');
    expect(file.readAsStringSync(), isNot(contains('ana-files')), reason: 'nothing was written for the refused number');

    await tester.tap(find.byKey(const Key('form-field-keep_days')));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.enterText(find.byKey(const Key('form-field-keep_days')), '7');
    await tester.pump(const Duration(milliseconds: 300));
    await tester.enterText(find.byKey(const Key('form-field-folder')), 'D:/ana/telemetry');
    await tester.tap(find.byKey(const Key('telemetry-new-add')));
    await tester.pump(const Duration(seconds: 3));
    await until(() => file.readAsStringSync().contains('ana-files'), 'the exporter to be written');
    final written = file.readAsStringSync();
    debugPrint('canoa.cfg:\n$written');
    expect(written, contains('keep_days = 7'));
    expect(written, contains('D:/ana/telemetry'));
    expect(written, isNot(contains('[redacted]')));
    if (environment['CANOA_TEST_FORM_CONTROL'] == '1') expect(written, contains('keep_days = 70'), reason: 'the control: what was not typed');

    final loaded = await _loaded();
    debugPrint('loaded libraries with "guatiao" or "canoa": ${loaded.where((name) => RegExp('guatiao|canoa', caseSensitive: false).hasMatch(name)).toList()}');
    expect(loaded.where((name) => name.toLowerCase().contains(library.toLowerCase())), isNotEmpty, reason: 'the app\'s one library is loaded');
    expect(loaded.where((name) => name.toLowerCase().contains('guatiao')), isEmpty, reason: 'no library of guatiao\'s own is loaded');
    await tester.pump(const Duration(seconds: 1));
  });
}
