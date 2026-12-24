// The full page's end of a hand-over: the page opens, joins the panel on the name its address came with, opens the conversation,
// and only then takes the draft, the files and the place. A page opened with a name nobody answers to is an ordinary page.
import 'dart:async';
import 'dart:convert';

import 'package:caney/instance_link.dart';
import 'package:canoa/chat/attachments.dart';
import 'package:canoa/chat/conversation_view.dart';
import 'package:canoa/client/client_mode.dart';
import 'package:canoa/client/hand_over.dart';
import 'package:canoa/client/hand_over_platform.dart';
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/extension/tab_bridge.dart' show OpenTab;
import 'package:canoa/ledger/session_ledger.dart';
import 'package:canoa/main.dart';
import 'package:canoa/session_store.dart';
import 'package:canoa/shell/app_palette.dart';
import 'package:canoa/shell/canoa_layout.dart';
import 'package:canoa/shell/surface.dart';
import 'package:canoa/theme/look.dart';
import 'package:canoa/acp/client.dart' show VerifiedAgent;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/app_fixture.dart' show settle, until;
import 'fixtures/fake_tab_bridge.dart';
import 'fixtures/site_provider.dart';

/// The panel's end, over memory: the platform the page is given has the second channel and the name, and the panel joins on the first.
final class _Browser {
  _Browser({String? name}) : name = name ?? newLinkName() {
    final (first, second) = memoryChannels();
    _first = first;
    _second = second;
  }

  final String name;
  late final LinkChannel _first, _second;
  var asked = 0;

  late final platform = HandOverPlatform(
    channel: (_) => _second,
    takeName: () {
      asked++;
      return asked == 1 ? name : null;
    },
    showPage: () async => true,
  );

  Future<InstanceLink> panel() => InstanceLink.connect(_first, me: InstanceInfo(id: 'panel-$name', name: 'side panel'), side: LinkSide.first);
}

/// Starts a conversation in the chat-only app, so the ledger has it, and gives the ledger back.
Future<SessionLedger> _ledgerWithConversation(WidgetTester tester, SiteProvider provider) async {
  final ledger = SessionLedger(MemoryLedgerBackend());
  final store = SessionStore(ledger: ledger);
  addTearDown(store.dispose);
  await tester.binding.setSurfaceSize(const Size(380, 800));
  addTearDown(() => tester.binding.setSurfaceSize(null));
  await tester.pumpWidget(CanoaApp(
    store: store,
    config: const CanoaConfig(),
    tabBridge: FakeTabBridge(front: 1)..open(OpenTab(id: 1, title: 'Example', url: 'https://example.com/a')),
    browserProvider: Future.value(provider),
    mode: const ClientMode(chatOnly: true),
  ));
  await settle(tester);
  await tester.tap(find.byKey(const Key('related-new')).first);
  await until(tester, () => store.sessions.isNotEmpty && store.sessions.first.remoteSessionId != null, 'a conversation');
  await tester.pumpWidget(const SizedBox());
  await settle(tester);
  return ledger;
}

/// The whole app as the full page of the extension, with what the browser gives it.
Future<SessionStore> _page(WidgetTester tester, SessionLedger ledger, SiteProvider provider, HandOverPlatform? handOver) async {
  final store = SessionStore(ledger: ledger);
  addTearDown(store.dispose);
  await tester.binding.setSurfaceSize(const Size(1000, 800));
  addTearDown(() => tester.binding.setSurfaceSize(null));
  await tester.pumpWidget(CanoaApp(
    store: store,
    config: const CanoaConfig(),
    browserProvider: Future.value(provider),
    handOver: handOver,
  ));
  await settle(tester);
  return store;
}


/// What the panel does: joins the page's link and offers [conversation], and answers what it came to. Run in the test's own zone, so
/// that what the page does with it happens as the test lets time pass.
Future<(InstanceLink, HandOverResult)> _offer(WidgetTester tester, _Browser browser, HandedConversation conversation) async {
  InstanceLink? link;
  unawaited(browser.panel().then((made) => link = made));
  await until(tester, () => link != null, 'the link');
  HandOverResult? result;
  unawaited(sendHandOver(link!, encodeHandOver(conversation), conversation.id).then((done) => result = done));
  await until(tester, () => result != null, 'the answer');
  return (link!, result!);
}

HandedConversation _handed({String host = '', String session = 'p1', String text = 'Look at the third paragraph and', List<Attachment>? attachments, double? fromEnd}) => HandedConversation(
  id: newLinkName(),
  host: host.isEmpty ? sitePeer : host,
  session: session,
  text: text,
  attachments: attachments ?? [Attachment.image('shot.png', 'image/png', [1, 2, 3, 4, 5])],
  fromEnd: fromEnd,
);

String _composerText(WidgetTester tester) => tester.widget<EditableText>(find.byType(EditableText).last).controller.text;

void main() {
  group('the full page takes a conversation from the panel', () {
    testWidgets('opens it, then puts the draft and the files in, and tells the panel it has them', (tester) async {
      final provider = SiteProvider();
      final ledger = await _ledgerWithConversation(tester, provider);
      final browser = _Browser();
      final store = await _page(tester, ledger, provider, browser.platform);
      final (link, result) = await _offer(tester, browser, _handed());
      expect(result, isA<HandOverTaken>());
      await settle(tester);
      final session = store.selected!;
      expect(session.remoteSessionId, 'p1');
      expect(session.peerId, sitePeer);
      expect(store.sessions, hasLength(1), reason: 'the address\'s own open and the hand-over\'s are one');
      expect(session.draftText, 'Look at the third paragraph and');
      expect(session.attachments.single.name, 'shot.png');
      expect(session.attachments.single.bytes, [1, 2, 3, 4, 5]);
      expect(_composerText(tester), 'Look at the third paragraph and', reason: 'the page shows it, not only holds it');
      expect(session.pendingPlace, isNull);
      expect(browser.asked, 1, reason: 'the name is asked of the address once');
      await link.close();
    });

    testWidgets('refuses a conversation of a host this browser has no session of, and opens nothing', (tester) async {
      final provider = SiteProvider();
      final ledger = await _ledgerWithConversation(tester, provider);
      final browser = _Browser();
      final store = await _page(tester, ledger, provider, browser.platform);
      final (link, result) = await _offer(tester, browser, _handed(host: 'sha256:${'cd' * 32}'));
      expect(result, isA<HandOverRefused>());
      expect((result as HandOverRefused).why, contains('not paired'));
      await settle(tester);
      expect(store.sessions, isEmpty);
      await link.close();
    });

    testWidgets('refuses a session the ledger does not hold, even of a paired host', (tester) async {
      final provider = SiteProvider();
      final ledger = await _ledgerWithConversation(tester, provider);
      final browser = _Browser();
      final store = await _page(tester, ledger, provider, browser.platform);
      final (link, result) = await _offer(tester, browser, _handed(session: 'unknown-session'));
      expect(result, isA<HandOverRefused>());
      await settle(tester);
      expect(store.sessions.where((session) => session.remoteSessionId == 'unknown-session'), isEmpty);
      await link.close();
    });

    testWidgets('refuses a file over the composer\'s limit with its name, and the conversation is not opened for it', (tester) async {
      final provider = SiteProvider();
      final ledger = await _ledgerWithConversation(tester, provider);
      final browser = _Browser();
      final store = await _page(tester, ledger, provider, browser.platform);
      final (link, result) = await _offer(tester, browser, _handed(attachments: [Attachment.text('big.txt', 'x' * (maxAttachedText + 1))]));
      expect((result as HandOverRefused).why, contains('big.txt'));
      await settle(tester);
      expect(store.sessions.where((session) => session.draftText.isNotEmpty), isEmpty);
      await link.close();
    });
  });

  group('a page that is no hand-over\'s is an ordinary full page', () {
    testWidgets('a name nobody answers to says nothing, however long it waits', (tester) async {
      final provider = SiteProvider();
      final ledger = await _ledgerWithConversation(tester, provider);
      final browser = _Browser();
      final store = await _page(tester, ledger, provider, browser.platform);
      await tester.pump(const Duration(seconds: 31));
      await settle(tester);
      expect(browser.asked, 1);
      expect(find.byType(SnackBar), findsNothing);
      expect(find.textContaining('full page'), findsNothing);
      expect(store.sessions, isEmpty, reason: 'it is the page it would be without a name: it lands on a new session, none of the panel\'s');
    });

    testWidgets('a reload has no name to join on', (tester) async {
      final provider = SiteProvider();
      final ledger = await _ledgerWithConversation(tester, provider);
      final platform = HandOverPlatform(channel: (_) => throw StateError('no channel is made'), takeName: () => null, showPage: () async => false);
      await _page(tester, ledger, provider, platform);
      await tester.pump(const Duration(seconds: 31));
      expect(tester.takeException(), isNull);
    });

    testWidgets('a name that is no name is not joined', (tester) async {
      final provider = SiteProvider();
      final ledger = await _ledgerWithConversation(tester, provider);
      final platform = HandOverPlatform(channel: (_) => throw StateError('no channel is made'), takeName: () => 'x', showPage: () async => false);
      await _page(tester, ledger, provider, platform);
      await tester.pump(const Duration(seconds: 31));
      expect(tester.takeException(), isNull);
    });

    test('a page that is no part of the extension has no link to give', () {
      expect(platformHandOver(), isNull);
    });

    testWidgets('the panel itself never joins a link', (tester) async {
      final provider = SiteProvider();
      var asked = 0;
      final platform = HandOverPlatform(channel: (_) => throw StateError('no channel is made'), takeName: () { asked++; return newLinkName(); }, showPage: () async => false);
      final store = SessionStore();
      addTearDown(store.dispose);
      await tester.pumpWidget(CanoaApp(
        store: store,
        config: const CanoaConfig(),
        browserProvider: Future.value(provider),
        mode: const ClientMode(chatOnly: true),
        handOver: platform,
      ));
      await settle(tester);
      expect(asked, 0);
    });
  });

  group('the conversation view', () {
    Future<(SessionStore, ChatSession, ConversationHandle)> shown(WidgetTester tester) async {
      await tester.binding.setSurfaceSize(const Size(900, 700));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final store = SessionStore();
      addTearDown(store.dispose);
      final incoming = StreamController<String>();
      final client = VerifiedAgent.fromChild(
        label: 'Desk',
        messages: incoming.stream,
        decider: store.askPermission,
        close: () async {},
        send: (line) async {
          final message = jsonDecode(line) as Map<String, dynamic>;
          final id = message['id'];
          if (id == null || message['method'] == null) return;
          Object? result = <String, Object?>{};
          if (message['method'] == 'initialize') result = {'protocolVersion': 1, 'agentCapabilities': <String, Object?>{}};
          if (message['method'] == 'session/new') result = {'sessionId': 's-1'};
          if (message['method'] == 'session/prompt') result = {'stopReason': 'end_turn'};
          incoming.add(jsonEncode({'jsonrpc': '2.0', 'id': id, 'result': result}));
        },
      );
      await tester.runAsync(() async {
        await client.initialize();
        await client.openSession(cwd: '/work');
      });
      final session = store.addProviderSession(title: 'Long one', agent: 'Claude', peerId: client.peerId, remoteSessionId: 's-1');
      store.attachVerifiedClient(session.id, client, record: false);
      store.select(session.id);
      // One long reply, the transcript's height to scroll in.
      incoming.add(jsonEncode({
        'jsonrpc': '2.0',
        'method': 'session/update',
        'params': {
          'sessionId': 's-1',
          'update': {
            'sessionUpdate': 'agent_message_chunk',
            'content': {'type': 'text', 'text': [for (var i = 0; i < 120; i++) 'Paragraph number $i of a reply that is long enough to scroll in.'].join('\n\n')},
          },
        },
      }));
      await settle(tester);
      final handle = ConversationHandle();
      await tester.pumpWidget(
        MaterialApp(
          theme: themeFor(LookId.canoa, Brightness.dark),
          home: Scaffold(
            body: ListenableBuilder(
              listenable: store,
              builder: (_, _) => ConversationView(
                key: ValueKey(session.id),
                store: store,
                narrow: false,
                handle: handle,
                layout: CanoaLayout(),
                surfaces: WorkSurfaces(const []),
                welcome: const Text('Welcome'),
              ),
            ),
          ),
        ),
      );
      await settle(tester);
      return (store, session, handle);
    }

    testWidgets('says how far from its end it is scrolled, and shows a place a page handed over, and the draft', (tester) async {
      final (_, session, handle) = await shown(tester);
      expect(handle.placeFromEnd!(), lessThan(24), reason: 'a conversation that has just opened follows its end');
      handle.showPlace!(session, 1500);
      await settle(tester);
      expect(handle.placeFromEnd!(), closeTo(1500, 2));
      handle.setDraftText!(session, 'carried over');
      await tester.pump();
      expect(_composerText(tester), 'carried over');
    });

    testWidgets('a place handed over before the view exists is shown once it has laid out', (tester) async {
      final (store, session, _) = await shown(tester);
      session.pendingPlace = 900;
      // A view that is made again for the conversation, as the page does when it opens it.
      await tester.pumpWidget(const SizedBox());
      final handle = ConversationHandle();
      await tester.pumpWidget(
        MaterialApp(
          theme: themeFor(LookId.canoa, Brightness.dark),
          home: Scaffold(
            body: ConversationView(
              key: UniqueKey(),
              store: store,
              narrow: false,
              handle: handle,
              layout: CanoaLayout(),
              surfaces: WorkSurfaces(const []),
              welcome: const Text('Welcome'),
            ),
          ),
        ),
      );
      await settle(tester);
      expect(handle.placeFromEnd!(), closeTo(900, 2));
      expect(session.pendingPlace, isNull, reason: 'taken once');
    });
  });
}
