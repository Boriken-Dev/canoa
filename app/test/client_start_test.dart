// The simple start of the chat-only app, which the browser extension's panel and the Office pane show: a list of the conversations
// that belong to the page or the item (the assistant first, each with Resume) and New conversation, a composer with only the source
// and model pills, already set, and Open in the app for anything more. It asks for no folder.
import 'dart:io' show Directory;

import 'package:canoa/assistant/assistant.dart';
import 'package:canoa/client/client_mode.dart';
import 'package:canoa/client/related_sessions.dart';
import 'package:canoa/client/relation.dart';
import 'package:canoa/client/relation_source.dart';
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/desktop/control_client.dart' show ControlFailed;
import 'package:canoa/ledger/session_ledger.dart';
import 'package:canoa/l10n/app_text.dart';
import 'package:canoa/session_store.dart';
import 'package:canoa/theme/look.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/app_fixture.dart';
import 'fixtures/store_fixtures.dart' show PlatformTolerant;

final _peer = 'sha256:${'cd' * 32}';

/// A host that answers the assistant's two methods.
final class _Host {
  _Host({this.source = 'Scripted'});

  String? source;
  Object? openFails;
  final asked = <String>[];

  Future<Object?> call(String method, Map<String, Object?> params) async {
    asked.add(method);
    switch (method) {
      case 'assistant/info':
        return {'configured': source != null, 'source': source, 'preset': 'assistant'};
      case 'assistant/open':
        if (openFails case final failure?) throw failure;
        return {'session_id': 'o1', 'created': true, 'source': source, 'cwd': '/assistant', 'preset': 'assistant'};
    }
    throw ControlFailed(-32601, 'no such method $method');
  }
}

Widget _around(Widget child) => MaterialApp(
  debugShowCheckedModeBanner: false,
  theme: themeFor(LookId.canoa, Brightness.light),
  home: AppTextHost(language: 'en', child: Scaffold(body: SingleChildScrollView(child: child))),
);

void main() {
  setUpAll(() => goldenFileComparator = PlatformTolerant(Uri.file('${Directory.current.path}/test/client_start_test.dart')));

  group('the start list', () {
    final page = originRelation('https://example.com/a', title: 'Docs')!;

    Future<({SessionLedger ledger, _Host host, List<ChatSession> widened, List<Relation> started, List<LedgerEntry> resumed, List<int> opened})> pump(
      WidgetTester tester, {
      String? assistantSource = 'Scripted',
      Size size = const Size(390, 844),
    }) async {
      await tester.binding.setSurfaceSize(size);
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final ledger = SessionLedger(MemoryLedgerBackend());
      ledger.record(peerId: _peer, sessionId: 's1', entry: 'Desk', place: SessionPlace.browser, title: 'Summarise this page', relation: page);
      ledger.record(peerId: _peer, sessionId: 's2', entry: 'Desk', place: SessionPlace.browser, title: 'Check the figures', relation: page);
      await tester.runAsync(ledger.flush);
      final store = SessionStore(ledger: ledger);
      addTearDown(store.dispose);
      final source = ManualRelation(page);
      addTearDown(source.dispose);
      final host = _Host(source: assistantSource);
      final widened = <ChatSession>[];
      final draft = store.createDraft(title: 'Assistant');
      final assistant = AssistantController(host.call, attach: (_) async => draft, widen: widened.add);
      addTearDown(assistant.dispose);
      await tester.runAsync(assistant.refresh);
      final started = <Relation>[], resumed = <LedgerEntry>[], opened = <int>[];
      await tester.pumpWidget(_around(RelatedSessions(
        source: source,
        ledger: ledger,
        store: store,
        assistant: assistant,
        onNew: (relation) async => started.add(relation),
        onResume: (entry) async => resumed.add(entry),
        onOpenFullApp: () => opened.add(1),
      )));
      await frames(tester);
      return (ledger: ledger, host: host, widened: widened, started: started, resumed: resumed, opened: opened);
    }

    testWidgets('lists the assistant first, then the conversations of the page each with Resume, and New conversation', (tester) async {
      await pump(tester);
      expect(find.byKey(const Key('start-assistant')), findsOneWidget);
      expect(find.text('New conversation'), findsOneWidget);
      expect(find.text('New session'), findsNothing);
      expect(find.text('Earlier on example.com'), findsOneWidget);
      expect(find.text('Summarise this page'), findsOneWidget);
      expect(find.text('Check the figures'), findsOneWidget);
      expect(find.text('Resume'), findsNWidgets(3), reason: 'the assistant and the two earlier conversations');
      final assistantTop = tester.getTopLeft(find.byKey(const Key('start-assistant'))).dy;
      expect(assistantTop, lessThan(tester.getTopLeft(find.byKey(const Key('related-name'))).dy));
      expect(assistantTop, lessThan(tester.getTopLeft(find.text('Summarise this page')).dy));
    });

    testWidgets('asks for no folder or workspace', (tester) async {
      await pump(tester);
      for (final absent in const ['new-session-folder', 'new-session-kind', 'new-session-host', 'new-session-browse']) {
        expect(find.byKey(Key(absent)), findsNothing, reason: absent);
      }
      expect(find.textContaining('workspace', findRichText: true), findsNothing);
      expect(find.textContaining('Choose a'), findsNothing);
    });

    testWidgets('Resume on the assistant asks the host for it and shows it in the centre', (tester) async {
      final run = await pump(tester);
      await tester.tap(find.byKey(const Key('start-assistant-resume')));
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 50)));
      await frames(tester);
      expect(run.host.asked, ['assistant/info', 'assistant/open']);
      expect(run.widened, hasLength(1));
    });

    testWidgets('Resume on a conversation of the page resumes that one, and New conversation starts one for the page', (tester) async {
      final run = await pump(tester);
      await tester.tap(find.byKey(ValueKey('related-resume ${LedgerEntry.keyOf(_peer, 's2')}')));
      await frames(tester);
      expect(run.resumed.map((entry) => entry.sessionId), ['s2']);
      await tester.tap(find.byKey(const Key('related-new')));
      await frames(tester);
      expect(run.started, [page]);
    });

    testWidgets('Open in the app is one button, and it is the only way out of the chat', (tester) async {
      final run = await pump(tester);
      expect(find.text('Open in Canoa'), findsOneWidget);
      await tester.ensureVisible(find.byKey(const Key('start-open-in-app')));
      await tester.tap(find.byKey(const Key('start-open-in-app')));
      await frames(tester);
      expect(run.opened, [1]);
    });

    testWidgets('a host with no assistant lists none', (tester) async {
      await pump(tester, assistantSource: null);
      expect(find.byKey(const Key('start-assistant')), findsNothing);
      expect(find.text('Resume'), findsNWidgets(2));
    });

    testWidgets('an assistant the host cannot open says why, in the list', (tester) async {
      final run = await pump(tester);
      run.host.openFails = const ControlFailed(-32002, 'the assistant\'s source is not running');
      await tester.tap(find.byKey(const Key('start-assistant-resume')));
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 50)));
      await frames(tester);
      expect(find.byKey(const Key('related-failed')), findsOneWidget);
      expect(find.textContaining('the assistant\'s source is not running'), findsOneWidget);
      expect(run.widened, isEmpty);
    });

    for (final (name, size) in const [('desktop', Size(1280, 800)), ('phone', Size(390, 844))]) {
      testWidgets('golden: the start list at $name width, the assistant first', (tester) async {
        await pump(tester, size: size);
        await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/client_start_list_$name.png'));
      });
    }
  });

  group('the chat-only composer', () {
    final chatOnly = ClientMode(chatOnly: true);
    final config = const CanoaConfig().withPresets({presetDefault: const Preset(source: 'Pi')});

    testWidgets('starts on the default profile\'s source, with the source and model pills and nothing else to choose', (tester) async {
      await pumpApp(tester, SessionStore(), config: config, mode: chatOnly);
      await settle(tester);
      expect(find.descendant(of: find.byKey(const Key('new-session-source')), matching: find.text('Pi')), findsOneWidget);
      expect(find.byKey(const Key('option-model')), findsOneWidget, reason: 'the model pill is there');
      for (final absent in const [
        'option-effort', 'option-mode', 'new-session-kind', 'new-session-folder', 'new-session-host', 'new-session-place', 'new-session-browse',
      ]) {
        expect(find.byKey(Key(absent)), findsNothing, reason: absent);
      }
      expect(find.text('RECENT WORKSPACES'), findsNothing);
      expect(find.text('Choose a workspace'), findsNothing);
      await finish(tester);
    });

    testWidgets('the picker the source pill opens lists the agent and model only, with no effort and no mode', (tester) async {
      await pumpApp(tester, SessionStore(), config: config, mode: chatOnly);
      await settle(tester);
      await tester.tap(find.byKey(const Key('new-session-source')));
      await frames(tester);
      expect(find.byKey(const Key('session-picker')), findsOneWidget);
      expect(find.byKey(const Key('picker-favourites')), findsOneWidget, reason: 'the agents are there');
      expect(find.byKey(const Key('option-effort')), findsNothing);
      expect(find.byKey(const Key('picker-mode-default')), findsNothing);
      expect(find.text('Mode'), findsNothing);
      expect(find.text('Effort'), findsNothing);
      await finish(tester);
    });

    testWidgets('the whole app\'s picker still has the effort and the mode', (tester) async {
      await pumpApp(tester, SessionStore()..createDraft(title: 'Work'), config: config);
      await settle(tester);
      await tester.tap(find.byKey(const Key('new-session-source')));
      await frames(tester);
      expect(find.byKey(const Key('option-effort')), findsOneWidget);
      expect(find.byKey(const Key('picker-mode-default')), findsOneWidget);
      await finish(tester);
    });

    testWidgets('the whole app is unchanged: it still offers the kind, the folder and the mode', (tester) async {
      await pumpApp(tester, SessionStore()..createDraft(title: 'Work'), config: config);
      await settle(tester);
      expect(find.byKey(const Key('option-mode')), findsOneWidget);
      expect(find.byKey(const Key('new-session-source')), findsOneWidget);
      await finish(tester);
    });

    for (final (name, size) in const [('desktop', Size(1280, 800)), ('phone', Size(390, 844))]) {
      testWidgets('golden: the new conversation at $name width, the pills already set', (tester) async {
        // The chat-only page follows the browser's light or dark; these pictures are of a dark browser.
        tester.platformDispatcher.platformBrightnessTestValue = Brightness.dark;
        addTearDown(tester.platformDispatcher.clearPlatformBrightnessTestValue);
        await pumpApp(tester, SessionStore(), config: config, mode: chatOnly, size: size);
        await settle(tester);
        await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/client_start_composer_$name.png'));
        await finish(tester);
      });
    }
  });

  group('the link to the whole app', () {
    test('names the conversation it opens on and drops the chat-only mode', () {
      final link = ClientMode.fullAppOf(
        Uri.parse('chrome-extension://abc/ui/index.html?view=panel&mode=chat&relation=origin:https://a.test&conversation=old'),
        conversation: 'sha256:aa\ns1',
      );
      expect(link.queryParameters, {'view': 'full', 'conversation': 'sha256:aa\ns1'});
      expect(ClientMode.conversationOf(link), 'sha256:aa\ns1');
    });

    test('the assistant has its own value, and a ledger key is never taken for it', () {
      expect(ClientMode.parseConversation('assistant'), const ConversationLink.assistant());
      expect(ClientMode.parseConversation('assistant')!.isAssistant, isTrue);
      final key = LedgerEntry.keyOf(_peer, 'assistant');
      final ledger = ClientMode.parseConversation(key)!;
      expect(ledger.isAssistant, isFalse);
      expect(ledger.key, key);
      expect(ClientMode.parseConversation(null), isNull);
      expect(ClientMode.parseConversation(''), isNull);
      final link = ClientMode.fullAppOf(Uri.parse('https://canoa.example/app/?mode=chat'), conversation: ClientMode.assistantConversation);
      expect(ClientMode.parseConversation(ClientMode.conversationOf(link)), const ConversationLink.assistant());
    });

    test('names none when no conversation is in front', () {
      final link = ClientMode.fullAppOf(Uri.parse('https://canoa.example/app/?mode=chat&conversation=old'));
      expect(link.queryParameters, {'view': 'full'});
      expect(ClientMode.conversationOf(link), isNull);
    });
  });
}
