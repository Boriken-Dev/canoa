// A permission card waiting: the composer says a message declines and redirects, sending refuses once and sends the text, and a plain
// Deny stops the turn. With Enter set to steer, the queue button only queues: the request, its card and the turn stay as they were.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:canoa/acp/client.dart';
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/ledger/session_ledger.dart';
import 'package:canoa/main.dart';
import 'package:canoa/session_store.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/store_fixtures.dart' show PlatformTolerant;

const _redirectHint = 'Send a message to decline and redirect the agent';

/// An agent in memory, speaking v1: a prompt is never answered, so the turn stays open while the request waits.
final class _Agent {
  final incoming = StreamController<String>();
  final sent = <Map<String, dynamic>>[];
  late VerifiedAgent client;

  Future<ChatSession> start(SessionStore store) async {
    client = VerifiedAgent.fromChild(
      label: 'Scripted',
      messages: incoming.stream,
      decider: store.askPermission,
      close: () async {},
      send: (line) async {
        final message = jsonDecode(line) as Map<String, dynamic>;
        sent.add(message);
        if (message['method'] == 'initialize') {
          reply(message['id'], {
            'protocolVersion': 1,
            'agentCapabilities': {'promptCapabilities': {'embeddedContext': true}},
          });
        } else if (message['method'] == 'session/new') {
          reply(message['id'], {'sessionId': 's1'});
        } else if (message['id'] != null && message['method'] != null && message['method'] != 'session/prompt') {
          reply(message['id'], <String, Object?>{});
        }
      },
    );
    await client.initialize();
    final opened = await client.openSession(cwd: '/work');
    final session = store.addProviderSession(title: 'Scripted', agent: 'Scripted', peerId: client.peerId, remoteSessionId: opened.id);
    store.attachVerifiedClient(session.id, client);
    store.select(session.id);
    return session;
  }

  void reply(Object? id, Object? result) => incoming.add(jsonEncode({'jsonrpc': '2.0', 'id': id, 'result': result}));

  void ask(int id) => incoming.add(jsonEncode({
    'jsonrpc': '2.0', 'id': id, 'method': 'session/request_permission',
    'params': {
      'sessionId': 's1',
      'toolCall': {'toolCallId': 't$id', 'title': 'Edit calc.js', 'kind': 'edit', 'rawInput': {'file_path': 'calc.js'}},
      'options': [
        {'optionId': 'allow-once', 'name': 'Yes', 'kind': 'allow_once'},
        {'optionId': 'reject', 'name': 'No', 'kind': 'reject_once'},
      ],
    },
  }));

  Map<String, dynamic>? answerTo(int id) => sent.where((message) => message['id'] == id && message['method'] == null).firstOrNull;
  List<Map<String, dynamic>> calls(String method) => [for (final message in sent) if (message['method'] == method) message];
}

Future<void> _settle(WidgetTester tester) async {
  await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 40)));
  // A v1 prompt is handed over after a zero-length timer, which only an elapsed pump runs.
  await tester.pump();
  await tester.pump(Duration.zero);
}

Finder get _field => find.byType(TextField).last;

Future<(_Agent, ChatSession, SessionStore)> _waiting(
  WidgetTester tester, {
  Size size = const Size(1100, 900),
  WhileWorking whileWorking = WhileWorking.queue,
}) async {
  await tester.binding.setSurfaceSize(size);
  addTearDown(() => tester.binding.setSurfaceSize(null));
  final store = SessionStore();
  final agent = _Agent();
  final session = await tester.runAsync(() => agent.start(store)) as ChatSession;
  await tester.pumpWidget(CanoaApp(store: store, config: CanoaConfig(sessions: LedgerSettings(whileWorking: whileWorking))));
  await tester.pump();
  // A first message leaves the turn open, as it is when an agent asks for leave.
  await tester.enterText(_field, 'Fix the sums');
  await tester.pump();
  await tester.tap(find.byTooltip('Send'));
  await _settle(tester);
  agent.ask(7);
  await _settle(tester);
  return (agent, session, store);
}

String? _hintOf(WidgetTester tester) => tester.widget<TextField>(_field).decoration?.hintText;

void main() {
  setUpAll(() => goldenFileComparator = PlatformTolerant(Uri.file('${Directory.current.path}/test/refuse_redirect_test.dart')));

  testWidgets('while a card waits the composer says a message declines and redirects', (tester) async {
    final (_, session, _) = await _waiting(tester);
    expect(session.pendingPermissions, hasLength(1));
    expect(_hintOf(tester), _redirectHint);
  });

  testWidgets('the placeholder is the usual one again once the card is answered', (tester) async {
    final (agent, session, _) = await _waiting(tester);
    await tester.tap(find.byKey(const Key('permission-primary')));
    await _settle(tester);
    expect(session.pendingPermissions, isEmpty);
    expect(_hintOf(tester), isNot(_redirectHint));
    expect(agent.answerTo(7)?['result'], {'outcome': {'outcome': 'selected', 'optionId': 'allow-once'}});
  });

  /// The first turn ends: what waits in the queue goes.
  Future<void> endTurn(WidgetTester tester, _Agent agent) async {
    agent.reply(agent.calls('session/prompt').first['id'], {'stopReason': 'end_turn'});
    await _settle(tester);
    await _settle(tester);
  }

  Future<void> enter(WidgetTester tester, String text) async {
    await tester.enterText(_field, text);
    await tester.pump();
    await tester.testTextInput.receiveAction(TextInputAction.send);
    await _settle(tester);
  }

  Future<void> queueButton(WidgetTester tester, String text) async {
    await tester.enterText(_field, text);
    await tester.pump();
    await tester.tap(find.byKey(const Key('composer-queue')));
    await _settle(tester);
  }

  testWidgets('Enter refuses once, with the agent\'s own refusal, and the text goes to the agent', (tester) async {
    final (agent, session, store) = await _waiting(tester);
    await enter(tester, 'Edit calc.ts instead');
    expect(agent.answerTo(7)?['result'], {'outcome': {'outcome': 'selected', 'optionId': 'reject'}});
    expect(session.pendingPermissions, isEmpty);
    expect(agent.calls('session/cancel'), isEmpty, reason: 'a redirect does not stop the turn');
    expect(session.queue.map((message) => message.text), ['Edit calc.ts instead'], reason: 'the turn is still open, so it waits its end');
    await endTurn(tester, agent);
    final prompts = agent.calls('session/prompt');
    expect(prompts, hasLength(2));
    expect(jsonEncode(prompts.last['params']), contains('Edit calc.ts instead'));
    expect(store.selected!.queue, isEmpty);
  });

  group('with Enter set to steer, the queue button only queues', () {
    testWidgets('it answers nothing and the message waits for the turn to end', (tester) async {
      final (agent, session, store) = await _waiting(tester, whileWorking: WhileWorking.steer);
      await queueButton(tester, 'Edit calc.ts instead');
      expect(session.pendingPermissions, hasLength(1), reason: 'the request stays');
      expect(find.byKey(const Key('permission-primary')), findsOneWidget, reason: 'and so does its card');
      expect(agent.answerTo(7), isNull);
      expect(agent.calls('session/cancel'), isEmpty);
      expect(session.queue.map((message) => message.text), ['Edit calc.ts instead']);
      // The person answers, the turn ends, and the message goes once.
      await tester.tap(find.byKey(const Key('permission-primary')));
      await _settle(tester);
      expect(agent.answerTo(7)?['result'], {'outcome': {'outcome': 'selected', 'optionId': 'allow-once'}});
      await endTurn(tester, agent);
      final prompts = agent.calls('session/prompt');
      expect(prompts, hasLength(2));
      expect(jsonEncode(prompts.last['params']), contains('Edit calc.ts instead'));
      expect(store.selected!.queue, isEmpty);
    });

    testWidgets('two requests waiting both stay', (tester) async {
      final (agent, session, _) = await _waiting(tester, whileWorking: WhileWorking.steer);
      agent.ask(8);
      await _settle(tester);
      expect(session.pendingPermissions, hasLength(2));
      await queueButton(tester, 'Later');
      expect(session.pendingPermissions, hasLength(2));
      expect(agent.answerTo(7), isNull);
      expect(agent.answerTo(8), isNull);
      expect(session.queue.map((message) => message.text), ['Later']);
    });

    testWidgets('what is attached goes with the queued message', (tester) async {
      final (agent, session, store) = await _waiting(tester, whileWorking: WhileWorking.steer);
      expect(store.addAttachment(session, 'notes.txt', utf8.encode('remember the sums')), isNull);
      await queueButton(tester, 'Read the notes');
      expect(session.pendingPermissions, hasLength(1));
      expect(session.queue.single.attachments, hasLength(1));
      expect(session.attachments, isEmpty, reason: 'it left the draft with the message');
      await endTurn(tester, agent);
      final sent = jsonEncode(agent.calls('session/prompt').last['params']);
      expect(sent, contains('Read the notes'));
      expect(sent, contains('notes.txt'));
    });

    testWidgets('Enter declines and stops the turn, as the bolt does', (tester) async {
      final (agent, session, _) = await _waiting(tester, whileWorking: WhileWorking.steer);
      await enter(tester, 'Edit calc.ts instead');
      expect(agent.answerTo(7)?['result'], {'outcome': {'outcome': 'selected', 'optionId': 'reject'}});
      expect(agent.calls('session/cancel'), hasLength(1));
      expect(session.pendingPermissions, isEmpty);
    });
  });

  testWidgets('the bolt declines the request and stops the turn', (tester) async {
    final (agent, session, _) = await _waiting(tester);
    await tester.enterText(_field, 'Edit calc.ts instead');
    await tester.pump();
    await tester.tap(find.byKey(const Key('composer-steer')));
    await _settle(tester);
    expect(agent.answerTo(7)?['result'], {'outcome': {'outcome': 'selected', 'optionId': 'reject'}});
    expect(agent.calls('session/cancel'), hasLength(1));
    expect(session.pendingPermissions, isEmpty);
  });

  group('the words a screen reader is given', () {
    testWidgets('say what a waiting request changes, by what Enter does', (tester) async {
      final handle = tester.ensureSemantics();
      final (agent, _, _) = await _waiting(tester);
      expect(find.bySemanticsLabel(RegExp('Enter and the queue button decline it and queue this message; the bolt declines it and stops the turn')), findsOneWidget);
      await tester.tap(find.byKey(const Key('permission-primary')));
      await _settle(tester);
      expect(agent.answerTo(7), isNotNull);
      expect(find.bySemanticsLabel(RegExp('A request is waiting')), findsNothing, reason: 'with no request nothing is said');
      handle.dispose();
    });

    testWidgets('say the queue button only queues where Enter steers', (tester) async {
      final handle = tester.ensureSemantics();
      await _waiting(tester, whileWorking: WhileWorking.steer);
      expect(find.bySemanticsLabel(RegExp('Enter and the bolt decline it and stop the turn; the queue button only queues this message')), findsOneWidget);
      handle.dispose();
    });
  });

  testWidgets('a plain Deny answers the refusal and stops the turn', (tester) async {
    final (agent, session, _) = await _waiting(tester);
    await tester.tap(find.byKey(const Key('permission-deny')));
    await _settle(tester);
    expect(agent.answerTo(7)?['result'], {'outcome': {'outcome': 'selected', 'optionId': 'reject'}});
    expect(agent.calls('session/cancel'), hasLength(1));
    expect(session.pendingPermissions, isEmpty);
  });

  testWidgets('an empty message sends nothing and leaves the card waiting', (tester) async {
    final (agent, session, _) = await _waiting(tester);
    expect(find.byKey(const Key('composer-queue')), findsNothing, reason: 'there is nothing typed to send');
    await tester.tap(_field);
    await tester.testTextInput.receiveAction(TextInputAction.send);
    await _settle(tester);
    expect(session.pendingPermissions, hasLength(1));
    expect(agent.answerTo(7), isNull);
  });

  for (final (label, size) in [('phone', const Size(390, 844)), ('desktop', const Size(1280, 800))]) {
    testWidgets('the waiting card and the redirect placeholder draw at $label width', (tester) async {
      await _waiting(tester, size: size);
      expect(tester.takeException(), isNull);
      final hint = _hintOf(tester)!;
      expect(hint, label == 'phone' ? 'Message to decline and redirect' : _redirectHint);
      expect(tester.getSize(find.text(hint)).height, lessThan(30), reason: 'one line of placeholder at $label width');
      await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/refuse_redirect_$label.png'));
    });
  }
}
