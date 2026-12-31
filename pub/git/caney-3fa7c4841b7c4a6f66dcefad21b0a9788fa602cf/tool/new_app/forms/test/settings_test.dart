import 'dart:async';

import 'package:caney/appearance.dart';
import 'package:caney/shell.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:new_app/look.dart';
import 'package:new_app/settings.dart';

import 'memory_store.dart';

void main() {
  late Map<String, String> kept;
  setUp(() => kept = {});
  Settings open() {
    final settings = Settings(MemoryStore(kept, 'settings'));
    addTearDown(settings.dispose);
    return settings;
  }

  test('a save keeps what another tab chose before it', () async {
    final here = open(), there = open();
    var told = 0;
    there.addListener(() => told++);
    const chosen = AppearanceChoice(look: 'paper', mode: 'dark');
    await here.keepAppearance(chosen);
    there.take();
    there.take();
    expect((there.appearance, told), (chosen, 1));
    final draft = there.draft()..setValue('names', true);
    addTearDown(draft.dispose);
    await there.saveForm(draft);
    final next = open();
    expect((next.appearance, next.names), (chosen, true));
  });

  test('a file that does not read leaves the settings as they begin', () {
    kept['settings'] = '{"appearance": 3, "keys": 4}';
    expect(open().appearance, const AppearanceChoice());
  });

  test('an old unset field stays unset', () {
    kept['settings'] = '{"names": true, "person": null}';
    final draft = open().draft();
    addTearDown(draft.dispose);
    expect(draft.check(), isEmpty);
    expect(draft.holds('person'), isFalse);
  });

  test('a store that refuses leaves shortcuts and look in force', () async {
    final settings = Settings(_Store()..refuses = true);
    addTearDown(settings.dispose);
    await settings.change(() => settings.keys = {'find': 'Mod+J'});
    const chosen = AppearanceChoice(mode: 'dark');
    await settings.keepAppearance(chosen);
    expect(settings.keys, {'find': 'Mod+J'});
    expect(settings.appearance, chosen);
    final draft = settings.draft()..setValue('names', true);
    addTearDown(draft.dispose);
    await expectLater(settings.saveForm(draft), throwsStateError);
    expect(settings.names, isFalse);
  });

  test('two keys changed during a slow write are both kept', () async {
    final store = _Store()..held = Completer<void>();
    final settings = Settings(store);
    addTearDown(settings.dispose);
    final first = settings.change(
      () => settings.keys = {...settings.keys, 'find': 'Mod+J'},
    );
    final second = settings.change(
      () => settings.keys = {...settings.keys, 'rail': 'Mod+E'},
    );
    expect(settings.keys, {'find': 'Mod+J', 'rail': 'Mod+E'});
    store.held!.complete();
    await (first, second).wait;
    expect(Settings(store).keys, settings.keys);
  });

  test(
    'a key changed while a save is slow and the save are both kept',
    () async {
      final store = _Store()..held = Completer<void>();
      final settings = Settings(store);
      addTearDown(settings.dispose);
      final draft = settings.draft()..setValue('names', true);
      addTearDown(draft.dispose);
      final save = settings.saveForm(draft);
      final change = settings.change(() => settings.keys = {'find': 'Mod+J'});
      store.held!.complete();
      await (save, change).wait;
      final again = Settings(store);
      addTearDown(again.dispose);
      expect(again.names, isTrue);
      expect(again.keys, {'find': 'Mod+J'});
    },
  );

  testWidgets('the form refuses invalid text and keeps a valid save', (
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
    await tester.tap(find.text('Dark'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('General settings'));
    await tester.pumpAndSettle();

    await tester.enterText(find.byType(TextField), 'Ana' * 20);
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(find.text('Enter at most 40 characters.'), findsOneWidget);
    expect(kept['settings'], isNot(contains('Ana')));

    await tester.enterText(find.byType(TextField), 'Ana');
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(find.byType(TextField), findsNothing);
    final saved = open();
    expect(saved.appearance.mode, 'dark');
    final draft = saved.draft();
    addTearDown(draft.dispose);
    expect(draft.read('person'), 'Ana');
  });
}

class _Store implements SyncLayoutStore {
  String? text;
  bool refuses = false;
  Completer<void>? held;

  @override
  String? readNow() => text;

  @override
  Future<String?> read() async => text;

  @override
  Future<void> write(String to) async {
    await held?.future;
    if (refuses) throw StateError('full');
    text = to;
  }
}
