import 'dart:async';

import 'package:canoa/asks/ask_turns.dart';
import 'package:canoa/asks/asks_view.dart';
import 'package:canoa/rail/session_rail.dart';
import 'package:canoa/session_store.dart';
import 'package:canoa/surfaces/asks_surface.dart';
import 'package:canoa/shell/surface.dart';
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' as chat;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'acp_v2_test.dart' show FakeChannel, peerId, verified;
import 'fixtures/asks_fixture.dart';

Finder key(String name) => find.byKey(Key(name));

/// Scrolls [name] into sight, then presses it.
Future<void> press(WidgetTester tester, String name) async {
  await tester.ensureVisible(key(name));
  await tester.pump();
  await tester.tap(key(name));
  await settle(tester);
}

void main() {
  testWidgets('a card says everything to decide with, and is answered where it is read', (tester) async {
    final rig = AsksRig()..host.add(question('a1'));
    await rig.show(tester, AsksView(feature: rig.feature));

    expect(find.text('Which database should the portal use?'), findsOneWidget);
    expect(find.textContaining('it works with one host', findRichText: true), findsOneWidget);
    expect(find.text('I go on with SQLite behind an interface.'), findsOneWidget);
    expect(find.text('Needed: before the release'), findsOneWidget);
    expect(find.text('Recommended'), findsOneWidget);
    expect(find.text('Portal store'), findsOneWidget);
    expect(find.text('From Claude'), findsOneWidget);
    expect(find.text('Asked 30m ago'), findsOneWidget);
    expect(tester.widget<FilledButton>(key('ask-send-a1')).onPressed, isNull, reason: 'nothing picked or written yet');

    await press(tester, 'ask-choice-a1-2');
    await tester.enterText(key('ask-text-a1'), 'for the portal');
    await settle(tester);
    await press(tester, 'ask-send-a1');

    expect(rig.host.calls.last.$1, 'asks/answer');
    expect(rig.host.calls.last.$2, {'id': 'a1', 'revision': 1, 'choices': ['2'], 'text': 'for the portal'});
    // The card stays where it was answered and says what became of the answer.
    expect(key('ask-a1'), findsOneWidget);
    expect(find.text('Waiting: the agent gets your words with its next step.'), findsOneWidget);
    expect(find.descendant(of: key('ask-answer-a1'), matching: find.text('PostgreSQL')), findsOneWidget);
    expect(key('ask-change-a1'), findsOneWidget);
    expect(rig.opened, isEmpty, reason: 'answering needs no visit to the conversation');

    await press(tester, 'ask-open-a1');
    expect(rig.opened, ['a1']);
  });

  testWidgets('an answer given in another window is shown, and not written over', (tester) async {
    final rig = AsksRig()..host.add(question('a1'));
    await rig.show(tester, AsksView(feature: rig.feature));
    final other = rig.window();
    unawaited(other.model.start());
    await settle(tester);
    await press(tester, 'ask-choice-a1-2');
    // This window hears nothing of the other's answer before it sends its own.
    rig.host.holdPushes = true;
    other.model.pick('a1', '1');
    unawaited(other.model.answer('a1'));
    await settle(tester);

    await press(tester, 'ask-send-a1');

    expect((rig.host.asks['a1']!['answer'] as Map)['choices'], ['1'], reason: 'one answer, the first');
    expect(find.textContaining('This changed while you were looking at it'), findsOneWidget);
    expect(find.descendant(of: key('ask-answer-a1'), matching: find.text('SQLite')), findsOneWidget);
    expect(tester.widget<RadioGroup<String>>(find.byType(RadioGroup<String>)).groupValue, '2', reason: 'what was picked is kept');

    // Having seen it, the person may still send theirs.
    await press(tester, 'ask-send-a1');
    expect((rig.host.asks['a1']!['answer'] as Map)['choices'], ['2']);
  });

  testWidgets('the lists are chosen by state and by workspace', (tester) async {
    final rig = AsksRig()
      ..host.add(question('a1'))
      ..host.add({...question('a2', state: 'answered', workspace: 'c:/work/other'), 'title': 'Sign the release'})
      ..host.add({...question('a3', state: 'withdrawn', session: 's9'), 'title': 'Rename the crate', 'reason': 'The name stays.'});
    await rig.show(tester, AsksView(feature: rig.feature));

    expect(key('ask-a1'), findsOneWidget);
    expect(key('ask-a2'), findsNothing);

    await press(tester, 'asks-filter-answered');
    expect(key('ask-a2'), findsOneWidget);
    expect(key('ask-a1'), findsNothing);

    await press(tester, 'asks-filter-settled');
    await press(tester, 'ask-head-a3');
    expect(find.text('The agent no longer needs it: The name stays.'), findsOneWidget);
    expect(find.text('Withdrawn by the agent'), findsOneWidget);
    expect(find.textContaining('it does not serve several', findRichText: true), findsOneWidget, reason: 'a settled ask stays readable');
    expect(key('ask-reopen-a3'), findsOneWidget);
    expect(key('ask-open-a3'), findsNothing, reason: 'the app has no way to that conversation');
    expect(key('ask-send-a3'), findsNothing);

    await press(tester, 'asks-filter-answered');
    await tester.tap(key('asks-workspace'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('shop').last);
    await tester.pumpAndSettle();
    expect(find.text('No answer is waiting to be given.'), findsOneWidget);
  });

  testWidgets('what became of an answer is said, with what can be done about it', (tester) async {
    Map<String, Object?> answered(String id, Map<String, Object?> more) => {
      ...question(id, state: 'answered'),
      'title': id,
      'answer': {'at_ms': 1, 'choices': <Object?>['1']},
      'waiting': true,
      ...more,
    };
    final rig = AsksRig()
      ..host.add(answered('a1', {'delivery': 'not_confirmed'}))
      ..host.add(answered('a2', {'delivery': 'waiting', 'held': 'the conversation is closed', 'held_code': 'closed'}))
      ..host.add(answered('a3', {'delivery': 'waiting', 'held': 'the limit daily stops new turns'}))
      ..host.add(answered('a4', {'delivery': 'waiting', 'held': 'ends with its connection', 'held_code': 'unkept'}));
    final gate = Completer<void>();
    rig.host.continued = gate.future;
    await rig.show(tester, AsksView(feature: rig.feature), size: const Size(800, 2400));
    await press(tester, 'asks-filter-answered');
    for (final id in ['a1', 'a2', 'a3', 'a4']) {
      await press(tester, 'ask-head-$id');
    }

    expect(find.text('Sent, but it is not known whether the agent got it.'), findsOneWidget);
    expect(find.text('The conversation is closed: it waits until the conversation is opened.'), findsOneWidget);
    expect(find.text('Held: the limit daily stops new turns'), findsOneWidget, reason: 'a reason with no code is the host\'s own words');
    expect(key('ask-continue-a2'), findsOneWidget);
    expect(key('ask-continue-a3'), findsOneWidget);
    expect(key('ask-continue-a4'), findsNothing, reason: 'that conversation can be handed no turn');
    expect(key('ask-send-again-a2'), findsNothing);

    await press(tester, 'ask-send-again-a1');
    expect(rig.changes.last, 'asks/send_again');

    await press(tester, 'ask-continue-a2');
    expect(find.text('Opening the conversation and waiting for the agent.'), findsOneWidget);
    expect(key('ask-continue-a2'), findsNothing);
    gate.complete();
    await settle(tester);
    expect(rig.changes.last, 'asks/continue');
    expect(find.text('The agent has it.'), findsOneWidget);
  });

  testWidgets('put off, asked back and left to the agent are each sent as such', (tester) async {
    final rig = AsksRig()..host.add(question('a1'));
    await rig.show(tester, AsksView(feature: rig.feature));
    expect(rig.feature.due.value, 1);

    await press(tester, 'ask-later-a1');
    await tester.tap(key('ask-later-tomorrow-a1'));
    await settle(tester);
    expect(rig.host.calls.last.$2['until_ms'], DateTime(2026, 3, 15, 9).millisecondsSinceEpoch);
    expect(find.text('Later, until Mar 15 9:00 AM'), findsOneWidget);
    expect(rig.feature.due.value, 0, reason: 'what is put off is not counted');
    await press(tester, 'ask-show-now-a1');
    expect(rig.feature.due.value, 1);

    expect(tester.widget<OutlinedButton>(key('ask-back-a1')).onPressed, isNull, reason: 'a question back needs words');
    await tester.enterText(key('ask-text-a1'), 'Which version?');
    await settle(tester);
    await press(tester, 'ask-back-a1');
    expect(rig.host.calls.last.$1, 'asks/reply');
    expect(find.textContaining('Which version?', findRichText: true), findsWidgets);
    expect(tester.widget<TextField>(key('ask-text-a1')).controller!.text, isEmpty);

    await press(tester, 'ask-dismiss-a1');
    expect(rig.host.calls.last.$1, 'asks/dismiss');
    expect(find.text('Left to the agent'), findsOneWidget);
  });

  testWidgets('references open where the ask is read', (tester) async {
    final rig = AsksRig()..host.add(question('a1'));
    await rig.show(tester, AsksView(feature: rig.feature));
    expect(rig.read, isEmpty, reason: 'nothing is read until asked');

    await press(tester, 'ask-reference-a1-0');
    expect(rig.read, ['c:/work/shop/docs/store.md']);
    expect(find.textContaining('One database for the portal.'), findsOneWidget);

    await press(tester, 'ask-reference-a1-1');
    expect(find.descendant(of: key('ask-reference-open-a1'), matching: find.text('https://example.org/portal')), findsOneWidget);
    expect(find.text('Open address'), findsOneWidget);

    await press(tester, 'ask-reference-a1-2');
    expect(find.text('A name the agent gave; there is nothing to open.'), findsOneWidget);
    await press(tester, 'ask-reference-a1-2');
    expect(key('ask-reference-open-a1'), findsNothing);
  });

  testWidgets('an ask is answered with the keyboard alone', (tester) async {
    final rig = AsksRig()..host.add(question('a1'));
    await rig.show(tester, AsksView(feature: rig.feature));

    Future<void> tabTo(String name) async {
      for (var i = 0; i < 40 && !_focusIn(name); i++) {
        await tester.sendKeyEvent(LogicalKeyboardKey.tab);
        await tester.pump();
      }
      expect(_focusIn(name), isTrue, reason: 'Tab reaches $name');
    }

    await tabTo('ask-choice-a1-1');
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await settle(tester);
    expect(rig.feature.model.draft('a1').choices, {'2'});

    await tabTo('ask-text-a1');
    tester.testTextInput.enterText('by keyboard');
    await settle(tester);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await settle(tester);

    expect(rig.host.calls.last.$2, {'id': 'a1', 'revision': 1, 'choices': ['2'], 'text': 'by keyboard'});
  });

  testWidgets('a screen reader is told what each part is', (tester) async {
    final semantics = tester.ensureSemantics();
    final rig = AsksRig()..host.add(question('a1'));
    await rig.show(tester, AsksView(feature: rig.feature));

    expect(find.bySemanticsLabel(RegExp('Question')), findsWidgets);
    expect(tester.getSemantics(key('ask-head-a1')), isSemantics(hasExpandedState: true, isExpanded: true, isButton: true, hasTapAction: true));
    expect(find.bySemanticsLabel(RegExp('Your words')), findsOneWidget);
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
    semantics.dispose();
  });

  testWidgets('the side panel has this conversation\'s, only where it has any', (tester) async {
    final rig = AsksRig()
      ..host.add(question('a1'))
      ..host.add({...question('a2', session: 's2'), 'title': 'Another conversation\'s', 'updated_ms': now.millisecondsSinceEpoch});
    ChatSession session(String remote) => ChatSession(id: 'c-$remote', title: 'Portal store', agent: 'Claude', status: SessionStatus.connected, remoteSessionId: remote);
    final surface = AsksSurface(() => rig.feature);
    final controller = SurfaceController(surface.id);
    await rig.show(tester, Builder(builder: (context) => SizedBox(width: 360, child: surface.build(context, session('s1'), controller))));

    expect(surface.available(session('s1')), isTrue);
    expect(surface.available(session('s3')), isFalse);
    expect(surface.badge(session('s1'), controller), '1');
    expect(key('ask-a1'), findsOneWidget);
    expect(key('ask-a2'), findsNothing);
    expect(find.text('Open 1'), findsOneWidget, reason: 'only this conversation\'s are counted');
    expect(key('asks-workspace'), findsNothing);
  });

  testWidgets('a conversation\'s row is marked while something waits, apart from its state', (tester) async {
    final rig = AsksRig()..host.add(question('a1'));
    final store = SessionStore();
    addTearDown(store.dispose);
    store.addRemoteSession(title: 'Portal store', agent: 'Claude', peerId: peerId, remoteSessionId: 's1', endpoint: Uri.parse('wss://example.org/acp'));
    await rig.show(tester, SessionRail(store: store, onNewSession: () {}, onSearch: () {}, onClose: (_) async {}, now: () => now, touch: false, asks: rig.feature), size: const Size(280, 800));

    expect(key('row-for-you'), findsOneWidget);
    expect(tester.widget<Icon>(key('row-for-you')).semanticLabel, '1 for you');
    expect(find.text('Needs you'), findsNothing, reason: 'the session is not stopped');

    rig.host.change('a1', {'state': 'withdrawn'});
    await settle(tester);
    expect(key('row-for-you'), findsNothing);
  });

  testWidgets('the person\'s answer in the conversation is linked to its ask', (tester) async {
    const turn =
        'The person answered while you worked. This is their word on each question and nothing more: it grants no permission.\n'
        '\na1 "Which database should the portal use?":\n  picked: "PostgreSQL"\n  wrote: for the portal';
    final rig = AsksRig()..host.add(question('a1', state: 'delivered'));
    final store = SessionStore();
    addTearDown(store.dispose);
    final turns = AskTurns()
      ..heard({
        'sessionUpdate': 'user_message_chunk',
        'content': {'type': 'text', 'text': turn, '_meta': {'dev.boriken.canoa/turn': {'service': 'asks', 'refs': ['a1']}}},
      });
    String? shown;
    rig.feature.show = () => shown = rig.feature.revealed.value;
    final renderers = askTurnRenderers(rig.feature, turns);
    await rig.show(
      tester,
      Builder(builder: (context) => Column(children: [
        renderers.drawEntry(context, chat.ChatEntry(MessageRole.user, turn, at: now))!,
        if (renderers.drawEntry(context, chat.ChatEntry(MessageRole.user, 'What I typed', at: now)) == null) const Text('drawn as usual'),
      ])),
    );

    expect(find.text('Your answer from For you'), findsOneWidget);
    expect(find.text('picked: "PostgreSQL"\nwrote: for the portal'), findsOneWidget);
    expect(find.textContaining('it grants no permission'), findsNothing);
    expect(find.text('drawn as usual'), findsOneWidget);

    await press(tester, 'ask-turn-whole');
    expect(find.textContaining('it grants no permission'), findsOneWidget);

    await press(tester, 'ask-turn-link-a1');
    expect(shown, 'a1');
  });

  testWidgets('the list brings up the ask it is told to show', (tester) async {
    final rig = AsksRig()
      ..host.add(question('a1'))
      ..host.add({...question('a2', state: 'delivered'), 'title': 'The one asked for'});
    await rig.show(tester, AsksView(feature: rig.feature));

    rig.feature.reveal('a2');
    await settle(tester);

    expect(key('ask-a2'), findsOneWidget);
    expect(key('ask-a1'), findsNothing);
    expect(find.text('The agent has it.'), findsNothing);
    expect(find.text('Given to the agent'), findsOneWidget);
  });

  test('a turn of the host\'s is noted from the conversation\'s updates', () async {
    final channel = FakeChannel();
    channel.respondTo = (frame) {
      if (frame['method'] == 'initialize') channel.answer(frame['id'] as int, {'protocolVersion': 1, 'agentCapabilities': <String, Object>{}});
      if (frame['method'] == 'session/new') channel.answer(frame['id'] as int, {'sessionId': 's1'});
    };
    final client = await verified(channel);
    await client.initialize();
    await client.createSession(cwd: '/work');
    final store = SessionStore();
    final session = store.addRemoteSession(title: 'T', agent: 'Claude', peerId: peerId, remoteSessionId: 's1', endpoint: Uri.parse('wss://example.org/acp'));
    store.attachVerifiedClient(session.id, client);
    const text = 'a1 "Which?":\n  picked: "SQLite"';

    channel.notify('s1', {
      'sessionUpdate': 'user_message_chunk',
      'content': {'type': 'text', 'text': text, '_meta': {'dev.boriken.canoa/turn': {'service': 'asks', 'refs': ['a1']}}},
    });
    await Future<void>.delayed(Duration.zero);

    expect(session.messages.single.text, text);
    expect(store.askTurns.refsOf(session.messages.single.text), ['a1']);
    expect(store.askTurns.refsOf('what the person typed'), isNull);
    await client.close();
    store.dispose();
  });
}

/// Whether the focus is on the widget keyed [name] or inside it.
bool _focusIn(String name) {
  final target = find.byKey(Key(name)).evaluate().firstOrNull;
  final focused = FocusManager.instance.primaryFocus?.context as Element?;
  if (target == null || focused == null) return false;
  if (identical(focused, target)) return true;
  var inside = false;
  focused.visitAncestorElements((ancestor) => !(inside = identical(ancestor, target)));
  return inside;
}
