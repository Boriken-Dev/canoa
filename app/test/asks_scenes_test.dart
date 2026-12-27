// Pictures of "For you": the list at a phone's width and a desktop's, light and dark, in both languages, at twice the text size,
// the side panel, the states after an answer and the answer in a conversation.
import 'package:canoa/asks/ask_turns.dart';
import 'package:canoa/asks/asks_view.dart';
import 'package:canoa/session_store.dart' show MessageRole;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' as chat;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/asks_fixture.dart';

AsksRig _rig(String language) {
  final es = language == 'es';
  return AsksRig()
    ..host.add(question('a1', language: language))
    ..host.add({
      ...question('a2', language: language, workspace: 'c:/work/other', session: 's2'),
      'title': es ? 'Firma la versión 0.4' : 'Sign the 0.4 release',
      'kind': 'todo',
      'choices': <Object?>[],
    })
    ..host.add({...question('a3', language: language, state: 'answered'), 'title': es ? 'Nombre del paquete' : 'Name of the package'});
}

const _sizes = {'phone': Size(360, 900), 'desktop': Size(1440, 900)};

void main() {
  for (final MapEntry(key: where, value: size) in _sizes.entries) {
    for (final brightness in Brightness.values) {
      testWidgets('the list, $where, ${brightness.name}', (tester) async {
        final language = brightness == Brightness.dark ? 'en' : 'es';
        final rig = _rig(language);
        await rig.show(tester, AsksView(feature: rig.feature), language: language, brightness: brightness, size: size);

        expect(tester.takeException(), isNull);
        await expectLater(find.byType(AsksView), matchesGoldenFile('goldens/asks_list_${brightness.name}_$where.png'));
      });

      testWidgets('the list at twice the text size, $where, ${brightness.name}', (tester) async {
        final language = brightness == Brightness.dark ? 'es' : 'en';
        tester.platformDispatcher.textScaleFactorTestValue = 2;
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        final rig = _rig(language);
        await rig.show(tester, AsksView(feature: rig.feature), language: language, brightness: brightness, size: size);

        final overflow = tester.takeException();
        expect(overflow, isNull, reason: overflow is FlutterError ? overflow.toStringDeep() : '$overflow');
        await expectLater(find.byType(AsksView), matchesGoldenFile('goldens/asks_large_${brightness.name}_$where.png'));
        // The buttons are reached by scrolling.
        await tester.ensureVisible(find.byKey(const Key('ask-send-a1')));
        await settle(tester);
        expect(tester.takeException(), isNull);
        await expectLater(find.byType(AsksView), matchesGoldenFile('goldens/asks_large_actions_${brightness.name}_$where.png'));
      });
    }
  }

  testWidgets('every state after an answer', (tester) async {
    Map<String, Object?> answered(String id, String title, Map<String, Object?> more) => {
      ...question(id, state: 'answered'),
      'title': title,
      'details': '',
      'meanwhile': null,
      'references': <Object?>[],
      'answer': {'at_ms': 1, 'choices': <Object?>['2'], 'text': 'for the portal'},
      'waiting': true,
      ...more,
    };
    final rig = AsksRig()
      ..host.add(answered('a1', 'Waiting for the agent', {'delivery': 'waiting', 'updated_ms': 3}))
      ..host.add(answered('a2', 'Not confirmed', {'delivery': 'not_confirmed', 'updated_ms': 2}))
      ..host.add(answered('a3', 'Held', {'delivery': 'waiting', 'held': 'closed', 'held_code': 'closed', 'updated_ms': 1}));
    await rig.show(tester, AsksView(feature: rig.feature), size: const Size(420, 1100));
    await tester.tap(find.byKey(const Key('asks-filter-answered')));
    await settle(tester);
    for (final id in ['a2', 'a3']) {
      await tester.ensureVisible(find.byKey(Key('ask-head-$id')));
      await tester.tap(find.byKey(Key('ask-head-$id')));
      await settle(tester);
    }
    await tester.drag(find.byKey(const Key('asks-list')), const Offset(0, 2000));
    // The ink of the last tap has faded, so no card is shaded for having been pressed.
    await tester.pumpAndSettle();

    expect(tester.takeException(), isNull);
    await expectLater(find.byType(AsksView), matchesGoldenFile('goldens/asks_states_desktop.png'));
  });

  testWidgets('one conversation\'s, beside it', (tester) async {
    final rig = _rig('en');
    await rig.show(tester, AsksView(feature: rig.feature, session: 's1'), size: const Size(380, 900));

    expect(tester.takeException(), isNull);
    await expectLater(find.byType(AsksView), matchesGoldenFile('goldens/asks_panel_desktop.png'));
  });

  for (final language in ['en', 'es']) {
    testWidgets('the answer in the conversation, $language', (tester) async {
      final turn = language == 'es'
          ? 'La persona respondió.\n\na1 "¿Qué base de datos usamos para el portal?":\n  eligió: "PostgreSQL"\n  escribió: para el portal'
          : 'The person answered.\n\na1 "Which database should the portal use?":\n  picked: "PostgreSQL"\n  wrote: for the portal';
      final rig = AsksRig()..host.add(question('a1', language: language, state: 'delivered'));
      final turns = AskTurns()
        ..heard({
          'sessionUpdate': 'user_message_chunk',
          'content': {'type': 'text', 'text': turn, '_meta': {'dev.boriken.canoa/turn': {'service': 'asks', 'refs': ['a1']}}},
        });
      await rig.show(
        tester,
        Builder(
          builder: (context) => Align(
            alignment: Alignment.topRight,
            child: Padding(
              padding: const EdgeInsets.all(12),
              child: askTurnRenderers(rig.feature, turns).drawEntry(context, chat.ChatEntry(MessageRole.user, turn, at: now)),
            ),
          ),
        ),
        language: language,
        size: const Size(420, 260),
      );

      expect(tester.takeException(), isNull);
      await expectLater(find.byType(Scaffold), matchesGoldenFile('goldens/asks_turn_${language}_desktop.png'));
    });
  }
}
