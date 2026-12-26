// The agent's own answers to a permission request, and Bypass: a mode the person chooses, shown while it lasts, and never an
// answer to a request that offers no way to allow.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:canoa/acp/agent_commands.dart';
import 'package:canoa/acp/client.dart';
import 'package:canoa/chat/agent_events.dart' show chatLimits;
import 'package:canoa/chat/modes.dart';
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/main.dart';
import 'package:canoa/session_store.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/examples.dart';
import 'fixtures/permission_answers.dart';
import 'fixtures/process_agent.dart';

/// An agent in memory, speaking v1, whose requests offer what a test gives them.
final class _Agent {
  final incoming = StreamController<String>();
  final sent = <Map<String, dynamic>>[];
  late VerifiedAgent client;

  Future<ChatSession> start(SessionStore store, {String label = 'Scripted'}) async {
    client = VerifiedAgent.fromChild(
      label: label,
      messages: incoming.stream,
      decider: store.askPermission,
      close: () async {},
      send: (line) async {
        final message = jsonDecode(line) as Map<String, dynamic>;
        sent.add(message);
        if (message['method'] == 'initialize') {
          reply(message['id'], {'protocolVersion': 1, 'agentCapabilities': <String, Object?>{}});
        } else if (message['method'] == 'session/new') {
          reply(message['id'], {'sessionId': 's1'});
        } else if (message['id'] != null && message['method'] != null && message['method'] != 'session/prompt') {
          reply(message['id'], <String, Object?>{});
        }
      },
    );
    await client.initialize();
    final opened = await client.openSession(cwd: '/work');
    final session = store.addProviderSession(title: label, agent: label, peerId: client.peerId, remoteSessionId: opened.id);
    store.attachVerifiedClient(session.id, client);
    store.select(session.id);
    return session;
  }

  void reply(Object? id, Object? result) => incoming.add(jsonEncode({'jsonrpc': '2.0', 'id': id, 'result': result}));

  void ask(int id, String title, List<Map<String, Object?>> options) => incoming.add(jsonEncode({
    'jsonrpc': '2.0', 'id': id, 'method': 'session/request_permission',
    'params': {
      'sessionId': 's1',
      'toolCall': {'toolCallId': 't$id', 'title': title, 'kind': 'edit', 'rawInput': {'file_path': 'a.txt'}},
      'options': options,
    },
  }));

  Map<String, dynamic>? answerTo(int id) => sent.where((message) => message['id'] == id && message['method'] == null).firstOrNull;
}

/// What Claude's adapter offers for an edit, and what ACP's other kind refuses for good.
const _all = [
  {'optionId': 'allow-once', 'name': 'Yes', 'kind': 'allow_once'},
  {'optionId': 'allow-always', 'name': 'Yes, and don\'t ask again for edits', 'kind': 'allow_always'},
  {'optionId': 'reject-always', 'name': 'No, never', 'kind': 'reject_always'},
  {'optionId': 'reject', 'name': 'No', 'kind': 'reject_once'},
];
const _noAllow = [
  {'optionId': 'reject', 'name': 'No', 'kind': 'reject_once'},
  {'optionId': 'reject-always', 'name': 'No, never', 'kind': 'reject_always'},
];
const _alwaysOnly = [
  {'optionId': 'allow-always', 'name': 'Always', 'kind': 'allow_always'},
  {'optionId': 'reject', 'name': 'No', 'kind': 'reject_once'},
];

Future<void> _settle(WidgetTester tester) async {
  await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
  await tester.pump();
}

Future<(_Agent, ChatSession, SessionStore)> _shown(WidgetTester tester, {CanoaConfig config = const CanoaConfig(), SessionStore? store}) async {
  await tester.binding.setSurfaceSize(const Size(1100, 900));
  addTearDown(() => tester.binding.setSurfaceSize(null));
  final kept = store ?? SessionStore();
  final agent = _Agent();
  final session = await tester.runAsync(() => agent.start(kept)) as ChatSession;
  await tester.pumpWidget(CanoaApp(store: kept, config: config));
  await tester.pump();
  return (agent, session, kept);
}


void main() {
  group('the agent\'s own answers', () {
    testWidgets('each option shows with the agent\'s name, refusals first, and the one chosen reaches the agent', (tester) async {
      final (agent, session, _) = await _shown(tester);
      agent.ask(5, 'Edit a.txt', _all);
      await _settle(tester);
      expect(await offered(tester), ['Deny', 'Allow once', 'Yes, and don\'t ask again for edits', 'No, never'], reason: 'Deny, allow once, then the rows: the always, the refusal for good');
      expect(find.text('Canoa cannot see or undo what Scripted keeps.'), findsNWidgets(2), reason: 'each of the agent\'s lasting answers says it is the agent\'s to keep');
      await answerWith(tester, 'Yes, and don\'t ask again for edits');
      await _settle(tester);
      expect(agent.answerTo(5)?['result'], {'outcome': {'outcome': 'selected', 'optionId': 'allow-always'}});
      expect(session.pendingPermissions, isEmpty);
    });

    testWidgets('a refusal for good is the agent\'s option too', (tester) async {
      final (agent, _, _) = await _shown(tester);
      agent.ask(6, 'Edit a.txt', _all);
      await _settle(tester);
      await answerWith(tester, 'No, never');
      await _settle(tester);
      expect(agent.answerTo(6)?['result'], {'outcome': {'outcome': 'selected', 'optionId': 'reject-always'}});
    });

    testWidgets('an option with no name is named by its kind, and one of a kind Canoa does not know is offered as it came', (tester) async {
      final (agent, _, _) = await _shown(tester);
      agent.ask(7, 'Edit a.txt', [
        {'optionId': 'a', 'kind': 'allow_once'},
        {'optionId': 'r', 'kind': 'reject_once'},
        {'optionId': 'v', 'name': 'Keep planning', 'kind': '_vendor'},
      ]);
      await _settle(tester);
      expect(await offered(tester), ['Deny', 'Allow once', 'Keep planning']);
      expect(find.textContaining('cannot see or undo'), findsOneWidget, reason: 'only the answer of a kind Canoa does not know is the agent\'s to keep');
      await answerWith(tester, 'Keep planning');
      await _settle(tester);
      expect(agent.answerTo(7)?['result'], {'outcome': {'outcome': 'selected', 'optionId': 'v'}});
    });

    testWidgets('a request with no option Canoa can read can only be cancelled', (tester) async {
      final (agent, _, _) = await _shown(tester);
      agent.ask(8, 'Edit a.txt', [{'optionId': 7}]);
      await _settle(tester);
      expect(find.byKey(const Key('permission-primary')), findsNothing);
      await tester.tap(find.text('Cancel the request'));
      await _settle(tester);
      expect(agent.answerTo(8)?['result'], {'outcome': {'outcome': 'cancelled'}});
    });
  });

  group('bypass', () {
    final bypass = ModeEntry(ownBypass, 'Bypass', own: true);

    testWidgets('is off by default: a request shows, and no banner does', (tester) async {
      final (agent, session, store) = await _shown(tester);
      expect(session.bypass, isFalse);
      expect(store.inBypass(session), isFalse);
      agent.ask(1, 'Edit a.txt', _all);
      await _settle(tester);
      expect(find.byKey(const Key('permission-card')), findsOneWidget);
      expect(find.byKey(const Key('bypass-mark')), findsNothing);
    });

    testWidgets('chosen in the mode control asks nothing, and answers allow once with no card', (tester) async {
      final (agent, session, _) = await _shown(tester);
      await tester.tap(find.byKey(const Key('option-mode')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Bypass').last);
      await tester.pumpAndSettle();
      expect(find.byType(AlertDialog), findsNothing);
      expect(session.bypass, isTrue);
      expect(find.byKey(const Key('bypass-banner')), findsNothing);
      expect(find.byKey(const Key('bypass-mark')), findsOneWidget);
      expect(find.descendant(of: find.byType(ListTile), matching: find.textContaining('Bypass')), findsOneWidget,
          reason: 'the session row says so too');

      agent.ask(2, 'Edit a.txt', _all);
      await _settle(tester);
      expect(find.byKey(const Key('permission-card')), findsNothing);
      expect(agent.answerTo(2)?['result'], {'outcome': {'outcome': 'selected', 'optionId': 'allow-once'}});
      expect(session.messages.last.text, contains('Bypass allowed'));
    });

    testWidgets('answers a request that offers only an always allow, and never one that offers no allow', (tester) async {
      final (agent, session, store) = await _shown(tester);
      await store.chooseMode(session, bypass);
      await tester.pump();
      agent.ask(4, 'Edit b.txt', _alwaysOnly);
      await _settle(tester);
      expect(find.byKey(const Key('permission-card')), findsNothing);
      expect(agent.answerTo(4)?['result'], {'outcome': {'outcome': 'selected', 'optionId': 'allow-always'}});
      agent.ask(3, 'Edit a.txt', _noAllow);
      await _settle(tester);
      expect(find.byKey(const Key('permission-card')), findsOneWidget);
      expect(agent.answerTo(3), isNull);
      expect(find.textContaining('Bypass answers only a request that offers to allow'), findsOneWidget);
      await tester.tap(find.byKey(const Key('permission-deny')));
      await _settle(tester);
      expect(agent.answerTo(3)?['result'], {'outcome': {'outcome': 'selected', 'optionId': 'reject'}});
    });

    testWidgets('with allow once only, a request that offers only an always allow is asked, and one that offers allow once is answered',
        (tester) async {
      final (agent, session, store) = await _shown(tester);
      store.bypassOnceOnly = true;
      agent.ask(20, 'Edit a.txt', _alwaysOnly);
      await _settle(tester);
      await store.chooseMode(session, bypass);
      await _settle(tester);
      expect(agent.answerTo(20), isNull, reason: 'it was waiting when Bypass was chosen, and offers no allow once');
      expect(session.pendingPermissions, hasLength(1));
      agent.ask(21, 'Edit b.txt', _alwaysOnly);
      await _settle(tester);
      expect(agent.answerTo(21), isNull);
      expect(find.byKey(const Key('permission-card')), findsOneWidget);
      agent.ask(22, 'Edit c.txt', _all);
      await _settle(tester);
      expect(agent.answerTo(22)?['result'], {'outcome': {'outcome': 'selected', 'optionId': 'allow-once'}});
    });

    testWidgets('answers the requests already waiting when it is chosen, except one with no allow', (tester) async {
      final (agent, session, store) = await _shown(tester);
      agent.ask(5, 'Edit a.txt', _all);
      agent.ask(6, 'Edit b.txt', _noAllow);
      await _settle(tester);
      expect(session.pendingPermissions, hasLength(2));
      await store.chooseMode(session, bypass);
      await _settle(tester);
      expect(agent.answerTo(5)?['result'], {'outcome': {'outcome': 'selected', 'optionId': 'allow-once'}});
      expect(agent.answerTo(6), isNull);
      expect(session.pendingPermissions, hasLength(1));
    });

    testWidgets('is left by choosing it again in the mode control, and the next request shows', (tester) async {
      final (agent, session, store) = await _shown(tester);
      await store.chooseMode(session, bypass);
      await tester.pump();
      expect(find.byKey(const Key('bypass-mark')), findsOneWidget);
      await tester.tap(find.byKey(const Key('option-mode')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Bypass').last);
      await tester.pumpAndSettle();
      expect(session.bypass, isFalse);
      expect(find.byKey(const Key('bypass-mark')), findsNothing);
      expect(find.byKey(const Key('bypass-banner')), findsNothing);
      expect(find.descendant(of: find.byType(ListTile), matching: find.textContaining('Bypass')), findsNothing);
      agent.ask(9, 'Edit a.txt', _all);
      await _settle(tester);
      expect(find.byKey(const Key('permission-card')), findsOneWidget);
      expect(agent.answerTo(9), isNull);
    });

    testWidgets('a request reaches only the conversation of the agent that sent it, whatever session id it chose', (tester) async {
      final store = SessionStore();
      final first = _Agent();
      final second = _Agent();
      final a = await tester.runAsync(() => first.start(store, label: 'First')) as ChatSession;
      final b = await tester.runAsync(() => second.start(store, label: 'Second')) as ChatSession;
      expect(a.remoteSessionId, b.remoteSessionId, reason: 'both agents chose s1');
      await store.chooseMode(a, bypass);
      second.ask(11, 'Edit a.txt', _all);
      await _settle(tester);
      expect(second.answerTo(11), isNull, reason: 'the first conversation\'s mode is not the second\'s');
      expect(b.pendingPermissions, hasLength(1));
      expect(a.pendingPermissions, isEmpty);
      expect(a.toolEntries, isEmpty, reason: 'its tool is drawn in its own conversation');
      expect(b.toolEntries.keys, ['t11']);
    });

    testWidgets('questions past the most a conversation holds are cancelled and said', (tester) async {
      final (agent, session, _) = await _shown(tester);
      for (var id = 100; id < 100 + chatLimits.pendingPermissions + 2; id++) {
        agent.ask(id, 'Edit a.txt', _all);
      }
      await _settle(tester);
      expect(session.pendingPermissions, hasLength(chatLimits.pendingPermissions));
      expect(agent.answerTo(100 + chatLimits.pendingPermissions)?['result'], {'outcome': {'outcome': 'cancelled'}});
      expect(session.messages.where((message) => message.text.contains('more requests than')), isNotEmpty);
    });
  });

  // The stand-in the coding-task test runs, as a real child: its requests offer every kind, and it remembers an "always" itself.
  final scripted = exampleBinary('stdio_agent');
  test('against the scripted agent, an always answer is the agent\'s to remember', () async {
    final dir = Directory.systemTemp.createTempSync('canoa-perm-');
    // The agent works in it, and Windows keeps it until the process has gone.
    addTearDown(() async {
      for (var tries = 0; ; tries++) {
        try {
          return dir.deleteSync(recursive: true);
        } on FileSystemException {
          if (tries > 100) rethrow;
          await Future<void>.delayed(const Duration(milliseconds: 100));
        }
      }
    });
    final store = SessionStore();
    final client = await startProcessAgent(
      AgentCommand(label: 'Scripted', program: scripted!, args: scriptedArgs('${dir.path}/s.json')),
      decider: store.askPermission,
      workingDirectory: dir.path,
    );
    addTearDown(client.close);
    final opened = await client.openSession(cwd: dir.path);
    final session = store.addProviderSession(title: 'S', agent: 'Scripted', peerId: client.peerId, remoteSessionId: opened.id);
    store.attachVerifiedClient(session.id, client);
    store.select(session.id);
    Future<void> until(bool Function() done) async {
      final deadline = DateTime.now().add(const Duration(seconds: 30));
      while (!done()) {
        if (DateTime.now().isAfter(deadline)) fail('timed out');
        await Future<void>.delayed(const Duration(milliseconds: 20));
      }
    }

    // A v1 prompt's answer is the end of its turn.
    final first = store.sendText('Rename addNumbers to sum');
    await until(() => session.pendingPermissions.isNotEmpty);
    final kinds = {for (final option in session.pendingPermissions.first.options) option.kind};
    expect(kinds, {'allow_once', 'allow_always', 'reject_once', 'reject_always'});
    store.choosePermission(session, session.pendingPermissions.first.options.firstWhere((option) => option.kind == 'allow_always'));
    await first;
    // The send is done once the agent has the message; a v1 turn ends later.
    await until(() => session.status != SessionStatus.working);
    var asked = false;
    void watch() => asked |= session.pendingPermissions.isNotEmpty;
    store.addListener(watch);
    await store.sendText('Go on with the rename');
    await until(() => session.status != SessionStatus.working);
    store.removeListener(watch);
    expect(session.messages.any((message) => message.text == 'Renamed everywhere.'), isTrue);
    expect(asked, isFalse, reason: 'the agent remembered the edit, and asked nothing');
  }, skip: exampleMissing('stdio_agent'), timeout: const Timeout(Duration(minutes: 1)));
}
