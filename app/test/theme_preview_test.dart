// A look or mode chosen in Settings is the whole app's at once and is written as it is chosen; the page's own preview
// shows the choice in a sample conversation.
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/session_store.dart';
import 'package:canoa/theme/look.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/app_fixture.dart';
import 'fixtures/look_of.dart';

String _look(WidgetTester tester) => lookOf(tester.widget<MaterialApp>(find.byType(MaterialApp)).theme!);

ThemeMode _mode(WidgetTester tester) => tester.widget<MaterialApp>(find.byType(MaterialApp)).themeMode!;

Future<List<CanoaConfig>> _open(WidgetTester tester) async {
  final written = await pumpApp(tester, SessionStore(),
      config: const CanoaConfig(look: canoaLookId, mode: 'dark'));
  await tester.tap(find.byKey(const ValueKey('section settings')));
  await frames(tester);
  await tester.tap(find.byKey(const Key('settings-nav-appearance')));
  await frames(tester);
  return written;
}

Future<void> _choose(WidgetTester tester, String key, String label) async {
  await tester.tap(find.byKey(Key(key)));
  await frames(tester);
  await tester.tap(find.text(label).last);
  await frames(tester);
}

void main() {
  testWidgets('picking a look or mode changes the app at once and writes it, with Settings still open', (tester) async {
    final written = await _open(tester);
    expect(_look(tester), canoaLookId);
    await _choose(tester, 'settings-look', 'Terminal');
    expect(find.byKey(const Key('settings-section-appearance')), findsOneWidget);
    expect(_look(tester), terminalLookId);
    expect(written.last.look, terminalLookId);
    await _choose(tester, 'settings-mode', 'Light');
    expect(_mode(tester), ThemeMode.light);
    expect(written.last.mode, 'light');
    expect(written.last.look, terminalLookId, reason: 'the second change keeps the first');
    expect(find.text('Save'), findsNothing);
    await finish(tester);
  });

  testWidgets('what was chosen is there when Settings is opened again', (tester) async {
    await _open(tester);
    await _choose(tester, 'settings-look', 'Terminal');
    await tester.tap(find.byKey(const ValueKey('section conversations')));
    await frames(tester);
    await tester.tap(find.byKey(const ValueKey('section settings')));
    await frames(tester);
    await tester.tap(find.byKey(const Key('settings-nav-appearance')));
    await frames(tester);
    expect(tester.widget<DropdownButton<String>>(find.byKey(const Key('settings-look'))).value, terminalLookId);
    await finish(tester);
  });
}
