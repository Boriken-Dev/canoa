// Settings over the layers extensions give: a value says which extension's defaults or enforced layer it comes from, and one an
// extension fixes is locked, naming the extension, with no way to change it from the page.
import 'dart:convert';
import 'dart:io';

import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/config/canoa_config_io.dart';
import 'package:canoa/config/config_layers.dart';
import 'package:canoa/settings/settings_row.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/settings_fixture.dart';
import 'fixtures/store_fixtures.dart';

const _mail = ConfigOrigin.extension('Mail', enforced: false);
const _proxy = ConfigOrigin.extension('Proxy', enforced: true);

/// The person's file over Mail's defaults, with Proxy fixing `desktop.start_hidden`.
CanoaConfig _config({Map<String, dynamic> own = const {'desktop': {'close_to_tray': false}}}) => CanoaConfig.fromLayers(
  decodeConfig('#!json\n${jsonEncode(own)}\n'),
  [(origin: _mail, data: {'desktop': {'close_to_tray': true, 'minimize_to_tray': true}})],
  enforced: [(origin: _proxy, data: {'desktop': {'start_hidden': true}})],
);

Finder _row(String title) => find.widgetWithText(SwitchRow, title);

void main() {
  setUpAll(() => goldenFileComparator = PlatformTolerant(Uri.file('${Directory.current.path}/test/settings_extension_layers_test.dart')));

  test('a layer the host reports is named by the extension in its label, or by its id', () {
    expect(originOfLayer({'id': 'ext-enforced:proxy', 'label': 'set by Proxy', 'role': 'enforced', 'extension': 'proxy'}), _proxy);
    expect(originOfLayer({'id': 'ext-defaults:mail', 'label': 'defaults of Mail', 'role': 'defaults', 'extension': 'mail'}), _mail);
    expect(originOfLayer({'id': 'ext-defaults:mail', 'label': '', 'role': 'defaults', 'extension': 'mail'}).extension, 'mail');
    expect(originOfLayer({'id': 'system', 'label': 'the system canoa.cfg', 'role': 'file'}), ConfigOrigin.system);
  });

  test('what an extension fixes shows in the value and is never written to the person\'s file', () {
    final config = _config();
    expect(config.startHidden, isTrue, reason: 'the enforced value');
    expect(config.closeToTray, isFalse, reason: 'the person overrides the defaults');
    expect(config.minimizeToTray, isTrue, reason: 'the extension\'s default');
    final written = decodeConfig(config.encode()).data;
    expect(written, {'desktop': {'close_to_tray': false}}, reason: 'neither the default nor the enforced value is copied into the file');
    expect(config.enforcedBy(const ['desktop', 'start_hidden'])?.extension, 'Proxy');
    expect(config.enforcedBy(const ['desktop']), isNotNull, reason: 'a change to the table would replace the fixed value');
    expect(config.enforcedBy(const ['desktop', 'close_to_tray']), isNull);
    expect(config.enforcedBy(const ['desktop', 'start_hidden', 'x']), isNotNull);
  });

  test('a hand-written value that contradicts an enforced one stays in the file', () {
    final config = _config(own: {'desktop': {'start_hidden': false, 'close_to_tray': false}});
    expect(config.startHidden, isTrue);
    expect(decodeConfig(config.encode()).data, {'desktop': {'start_hidden': false, 'close_to_tray': false}});
  });

  testWidgets('each value says where it comes from, and the enforced one is locked and cannot be toggled', (tester) async {
    final h = await openSettings(tester, config: _config(), section: 'general');
    expect(find.descendant(of: _row('Minimize the window to the tray'), matching: find.text('From the defaults of Mail')), findsOneWidget);
    expect(find.descendant(of: _row('Close the window to the tray'), matching: find.text('Overrides the defaults of Mail')), findsOneWidget);
    expect(find.byKey(const Key('setting-reset')), findsOneWidget, reason: 'only the overridden default has a way back');
    final fixed = _row('Start hidden in the tray');
    expect(find.descendant(of: fixed, matching: find.text('Set by Proxy')), findsOneWidget);
    expect(find.descendant(of: fixed, matching: find.byKey(const Key('setting-locked'))), findsOneWidget);
    expect(find.descendant(of: _row('Close the window to the tray'), matching: find.byKey(const Key('setting-locked'))), findsNothing);

    final control = find.descendant(of: fixed, matching: find.byType(Switch));
    expect(tester.widget<Switch>(control).value, isTrue, reason: 'it shows the extension\'s value');
    await tester.tap(control, warnIfMissed: false);
    await tester.pumpAndSettle();
    expect(h.applied, isEmpty, reason: 'the locked switch changes nothing');
    await tester.tap(find.text('Start hidden in the tray'), warnIfMissed: false);
    await tester.pumpAndSettle();
    expect(h.applied, isEmpty, reason: 'nor does a press on its words');

    await tester.tap(find.descendant(of: _row('Close the window to the tray'), matching: find.byType(Switch)));
    await tester.pumpAndSettle();
    expect(h.applied, hasLength(1), reason: 'a value no extension fixes is still the person\'s');
    expect(h.last.closeToTray, isTrue);
    expect(decodeConfig(h.last.encode()).data.containsKey('desktop'), isTrue);
    expect(((decodeConfig(h.last.encode()).data['desktop']) as Map).containsKey('start_hidden'), isFalse);
  });

  for (final (label, size) in [('desktop', const Size(1100, 900)), ('phone', const Size(390, 1200))]) {
    testWidgets('golden at $label width', (tester) async {
      await openSettings(tester, config: _config(), section: 'general', size: size);
      expect(tester.takeException(), isNull);
      await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/settings_extension_layers_$label.png'));
    });
  }
}
