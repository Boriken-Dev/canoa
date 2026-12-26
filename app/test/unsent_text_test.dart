// What is typed in a conversation and not sent stays with it: another conversation shows its own, the text is there on coming
// back, and it goes with the conversation into a window of its own and out of it again.
import 'package:canoa/popout/popout_view.dart' show PopoutChat;
import 'package:canoa/session_store.dart';
import 'package:canoa/tabs/session_tab_strip.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter/gestures.dart' show kSecondaryButton;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart' show TextField;

import 'fixtures/app_fixture.dart';
import 'fixtures/popout_windows.dart';
import 'fixtures/scripted_agent.dart';

String _typed(WidgetTester tester, Finder field) => tester.widget<TextField>(field).controller!.text;

void main() {
  testWidgets('unsent text stays with its conversation, in the main window and in one of its own', (tester) async {
    final store = SessionStore();
    final windows = FakeWindows(draw: true);
    await pumpApp(tester, store, popoutWindows: windows, around: windows.host, size: const Size(1900, 900));
    final agent = ScriptedAgent();
    final first = await tester.runAsync(() => agent.start(store)) as ChatSession;
    final second = await tester.runAsync(() => ScriptedAgent().start(store)) as ChatSession;
    final field = find.byType(TextField).last;

    store.select(first.id);
    await settle(tester);
    await tester.enterText(field, 'half a thought');
    await tester.pump();
    store.select(second.id);
    await settle(tester);
    expect(_typed(tester, field), isEmpty, reason: 'it was written to the other conversation');
    store.select(first.id);
    await settle(tester);
    expect(_typed(tester, field), 'half a thought');

    await tester.tap(find.descendant(of: find.byType(SessionTabStrip), matching: find.byKey(ValueKey(first.id))), buttons: kSecondaryButton);
    await settle(tester);
    await tester.tap(find.text('Move to new window'));
    await until(tester, () => find.byType(PopoutChat).evaluate().isNotEmpty, 'the window');
    final inWindow = find.descendant(of: find.byType(PopoutChat), matching: find.byType(TextField));
    expect(_typed(tester, inWindow), 'half a thought');
    await tester.enterText(inWindow, 'half a thought, and more');
    await tester.pump();
    await tester.tap(find.byKey(const Key('dock-back')));
    await until(tester, () => find.byType(PopoutChat).evaluate().isEmpty, 'the window to close');
    await settle(tester);
    expect(store.selectedId, first.id);
    expect(_typed(tester, field), 'half a thought, and more');

    // Once sent it is nobody's text any more, also after leaving and coming back; what is typed meanwhile is kept.
    await tester.tap(find.byTooltip('Send'));
    await until(tester, () => agent.sent.any((message) => message['method'] == 'session/prompt'), 'the message');
    await tester.enterText(field, 'the next one');
    agent.reply(agent.sent.lastWhere((message) => message['method'] == 'session/prompt')['id'], {'stopReason': 'end_turn'});
    await until(tester, () => first.status == SessionStatus.connected, 'the turn to end');
    store.select(second.id);
    await settle(tester);
    store.select(first.id);
    await settle(tester);
    expect(_typed(tester, field), 'the next one');
    await tester.enterText(field, '');
    store.select(second.id);
    await settle(tester);
    store.select(first.id);
    await settle(tester);
    expect(_typed(tester, field), isEmpty);
  });
}
