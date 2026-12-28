import 'package:caney/appearance.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:new_app/look.dart';
import 'package:new_app/settings.dart';

import 'memory_store.dart';

void main() {
  late Map<String, String> kept;
  setUp(() => kept = {});
  Settings open() => Settings(MemoryStore(kept, 'settings'));

  test('a change keeps what another tab chose before it', () {
    final here = open(), there = open();
    var told = 0;
    there.addListener(() => told++);
    const chosen = AppearanceChoice(look: 'paper', mode: 'dark');
    here.keepAppearance(chosen);
    there.take();
    there.take();
    expect((there.appearance, told), (chosen, 1));
    there.fields.setValue('names', true);
    final next = open();
    expect((next.appearance, next.names), (chosen, true));
    expect(next.fields.read('names'), true);
  });

  test('a file that does not read leaves the settings as they begin', () {
    kept['settings'] = '{"appearance": 3, "keys": 4}';
    expect(open().appearance, const AppearanceChoice());
  });

  testWidgets('a text is kept, and one that is refused is told and not kept', (
    tester,
  ) async {
    final settings = open();
    final appearance = Appearance(
      looks: looks,
      words: words,
      onChanged: settings.keepAppearance,
    );
    addTearDown(appearance.dispose);
    await tester.pumpWidget(
      MaterialApp(
        theme: appearance.look.theme(Brightness.light),
        home: Material(child: SettingsPage(settings, appearance)),
      ),
    );
    await tester.enterText(find.byType(TextField), 'Ana');
    await tester.enterText(find.byType(TextField), 'Ana' * 20);
    await tester.pump();
    expect(settings.fields.check().keys, ['person']);
    expect(find.text(settings.fields.check()['person']!), findsOneWidget);
    // The rest is still chosen and kept.
    await tester.tap(find.text('Dark'));
    await tester.pumpAndSettle();
    final next = open();
    expect(next.appearance.mode, 'dark');
    expect(next.fields.read('person'), 'Ana');
  });
}
