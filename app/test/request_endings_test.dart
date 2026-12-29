// How a permission request ended is said: taken back by the agent, the connection cut before an answer or between the press and
// the reply, refused because nobody answered, or answered in another window. And what stays under its step: who answered, what
// and when, as the host records it.
import 'dart:async';
import 'dart:convert';

import 'package:canoa/acp/client.dart';
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/main.dart';
import 'package:canoa/session_store.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

/// An agent in memory, whose link can be cut.
final class _Agent {
  final incoming = StreamController<String>();
  final sent = <Map<String, dynamic>>[];
  late VerifiedAgent client;

  Future<ChatSession> start(SessionStore store) async {
    client = VerifiedAgent.fromChild(
      label: 'Claude',
      messages: incoming.stream,
      decider: store.askPermission,
      close: () async {},
      send: (line) async {
        final message = jsonDecode(line) as Map<String, dynamic>;
        sent.add(message);
        if (message['method'] == 'initialize') {
          reply(message['id'], {
            'protocolVersion': 1,
            'agentCapabilities': <String, Object?>{},
            // The host that reads who answered, and takes it out before the agent.
            '_meta': {'dev.boriken.canoa/answers': true},
          });
        } else if (message['method'] == 'session/new') {
          reply(message['id'], {'sessionId': 's1'});
        } else if (message['id'] != null && message['method'] != null && message['method'] != 'session/prompt') {
          reply(message['id'], <String, Object?>{});
        }
      },
    );
    await client.initialize();
    final opened = await client.openSession(cwd: '/work/ledger');
    final session = store.addProviderSession(title: 'Claude', agent: 'Claude', peerId: client.peerId, remoteSessionId: opened.id);
    store.attachVerifiedClient(session.id, client);
    store.select(session.id);
    return session;
  }

  void _say(Map<String, Object?> message) => incoming.add(jsonEncode({'jsonrpc': '2.0', ...message}));

  void reply(Object? id, Object? result) => _say({'id': id, 'result': result});

  void notify(String method, Map<String, Object?> params) => _say({'method': method, 'params': params});

  void update(Map<String, Object?> update) => notify('session/update', {'sessionId': 's1', 'update': update});

  /// A tool call, then the request about it.
  void ask(Object id, {String call = 't1', String kind = 'edit', String title = 'Edit calc.js'}) {
    update({'sessionUpdate': 'tool_call', 'toolCallId': call, 'title': title, 'kind': kind, 'status': 'pending'});
    _say({
      'id': id,
      'method': 'session/request_permission',
      'params': {
        'sessionId': 's1',
        'toolCall': {'toolCallId': call, 'title': title, 'kind': kind},
        'options': [
          {'optionId': 'once', 'name': 'Allow once', 'kind': 'allow_once'},
          {'optionId': 'no', 'name': 'No', 'kind': 'reject_once'},
        ],
      },
    });
  }

  /// The link ends, as when the host stops.
  Future<void> cut() => incoming.close();

  Iterable<Map<String, dynamic>> get prompts => sent.where((message) => message['method'] == 'session/prompt');

  Map<String, dynamic>? answerTo(Object id) => sent.where((message) => message['id'] == id && message['method'] == null).firstOrNull;
}

Future<void> _settle(WidgetTester tester) async {
  for (var i = 0; i < 2; i++) {
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 30)));
    await tester.pump();
    // A v1 prompt is handed over after a zero-length timer, which only an elapsed pump runs.
    await tester.pump(Duration.zero);
  }
}

/// A conversation whose agent is asking about an edit, after the person's message.
Future<(_Agent, ChatSession, SessionStore)> _waiting(WidgetTester tester, {Object id = 7, String kind = 'edit', CanoaConfig config = const CanoaConfig()}) async {
  await tester.binding.setSurfaceSize(const Size(1100, 900));
  addTearDown(() => tester.binding.setSurfaceSize(null));
  final store = SessionStore();
  final agent = _Agent();
  final session = await tester.runAsync(() => agent.start(store)) as ChatSession;
  await tester.pumpWidget(CanoaApp(store: store, config: config));
  await tester.pump();
  await tester.enterText(find.byType(TextField).last, 'Fix the sums');
  await tester.pump();
  await tester.tap(find.byType(TextField).last);
  await tester.testTextInput.receiveAction(TextInputAction.send);
  await tester.pump();
  if (agent.prompts.isEmpty) await tester.tap(find.byTooltip('Send'));
  await _settle(tester);
  agent.ask(id, kind: kind);
  await _settle(tester);
  expect(find.byKey(const Key('permission-card')), findsOneWidget);
  return (agent, session, store);
}

Finder get _banner => find.byKey(const Key('request-ending'));

String _said(WidgetTester tester) => tester.widget<Text>(find.byKey(const Key('request-ending-text'))).data!;

Future<void> _allow(WidgetTester tester) async {
  await tester.tap(find.byKey(const Key('permission-primary')));
  await _settle(tester);
}

/// The host's record, as it tells every client.
Map<String, Object?> _answered(Map<String, Object?> answered, {String outcome = 'once', String call = 't1'}) => {
  'sessionId': 's1',
  'toolCallId': call,
  'at': DateTime.now().toUtc().toIso8601String(),
  'outcome': {'outcome': 'selected', 'optionId': outcome},
  'answered': answered,
};

void main() {
  setUp(() => answerDevice = const AnswerDevice('app'));
  tearDown(() => answerDevice = null);

  testWidgets('a request the agent takes back says so, and asking again is offered once the turn is over', (tester) async {
    final (agent, session, _) = await _waiting(tester);
    agent.notify(r'$/cancel_request', {'requestId': 7});
    await _settle(tester);

    expect(find.byKey(const Key('permission-card')), findsNothing);
    expect(_said(tester), 'Claude withdrew the request.');
    // The agent is still at work, so there is nothing to ask again yet.
    expect(find.byKey(const Key('request-ending-again')), findsNothing);

    agent.reply(agent.prompts.single['id'], {'stopReason': 'end_turn'});
    await _settle(tester);
    expect(find.text('Asking again sends your last message again, so the work may be done twice.'), findsOneWidget);
    expect(agent.prompts, hasLength(1), reason: 'nothing is sent by itself');

    await tester.tap(find.byKey(const Key('request-ending-again')));
    await _settle(tester);
    expect(agent.prompts, hasLength(2));
    expect(jsonEncode(agent.prompts.last['params']), contains('Fix the sums'));
    expect(_banner, findsNothing);
    expect(session.ending, isNull);
  });

  testWidgets('a turn that ends with its request still open has taken it back', (tester) async {
    final (agent, _, _) = await _waiting(tester);
    agent.reply(agent.prompts.single['id'], {'stopReason': 'end_turn'});
    await _settle(tester);
    expect(find.byKey(const Key('permission-card')), findsNothing);
    expect(_said(tester), 'Claude withdrew the request.');
  });

  testWidgets('a tool call that fails with its request open has taken it back', (tester) async {
    final (agent, _, _) = await _waiting(tester);
    agent.update({'sessionUpdate': 'tool_call_update', 'toolCallId': 't1', 'status': 'failed'});
    await _settle(tester);
    expect(_said(tester), 'Claude withdrew the request.');
  });

  testWidgets('a connection cut before an answer says none was sent, and Reconnect now is a press', (tester) async {
    final (agent, session, store) = await _waiting(tester);
    final asked = <ChatSession>[];
    store.reconnect = (session) async => asked.add(session);
    await tester.enterText(find.byType(TextField).last, 'a draft of mine');
    await tester.runAsync(agent.cut);
    await _settle(tester);

    expect(find.byKey(const Key('permission-card')), findsNothing);
    expect(_said(tester), 'The connection to Local ended before you answered. No answer was sent, and the file was not changed.');
    expect(agent.answerTo(7)?['result']?['outcome']?['optionId'], isNull);
    expect(find.text('a draft of mine'), findsOneWidget);
    expect(asked, isEmpty);
    expect(find.byKey(const Key('request-ending-again')), findsNothing);

    await tester.tap(find.byKey(const Key('request-ending-reconnect')));
    await _settle(tester);
    expect(asked, [session]);
    expect(agent.prompts, hasLength(1), reason: 'the draft is never sent by itself');
  });

  testWidgets('a connection cut before an answer about a command says it was not run', (tester) async {
    final (agent, _, _) = await _waiting(tester, kind: 'execute');
    await tester.runAsync(agent.cut);
    await _settle(tester);
    expect(_said(tester), 'The connection to Local ended before you answered. No answer was sent, and the command was not run.');
  });

  testWidgets('a connection cut between the press and the reply says it is not known whether the answer arrived', (tester) async {
    final (agent, _, _) = await _waiting(tester);
    await _allow(tester);
    expect(agent.answerTo(7)!['result']['outcome']['optionId'], 'once');
    await tester.runAsync(agent.cut);
    await _settle(tester);
    expect(_said(tester), 'Your answer was on its way when the connection ended. Canoa does not know if it arrived. Look at the file before you ask again.');
  });

  testWidgets('a connection cut after the call moved on has nothing to say of the answer', (tester) async {
    final (agent, _, _) = await _waiting(tester);
    await _allow(tester);
    agent.update({'sessionUpdate': 'tool_call_update', 'toolCallId': 't1', 'status': 'in_progress'});
    await _settle(tester);
    await tester.runAsync(agent.cut);
    await _settle(tester);
    expect(_banner, findsNothing);
  });

  testWidgets('a request nobody answered in time says it was refused, and so does its step', (tester) async {
    final (agent, session, _) = await _waiting(tester);
    agent.notify('_dev.boriken.canoa/approved', {'sessionId': 's1', 'toolCallId': 't1', 'by': 'window', 'outcome': 'refused'});
    await _settle(tester);
    expect(find.byKey(const Key('permission-card')), findsNothing);
    expect(_said(tester), "Nobody answered in time, so Claude's request was refused.");
    expect(find.textContaining('Refused: nobody answered in time'), findsOneWidget);
    expect(session.answers['t1']!.how, 'timeout');

    await tester.tap(find.byKey(const Key('request-ending-dismiss')));
    await tester.pump();
    expect(_banner, findsNothing);
  });

  testWidgets('a request answered in another window closes, and its step says where', (tester) async {
    final (agent, _, _) = await _waiting(tester, id: 'hub-perm-1');
    agent.notify('_dev.boriken.coqui.acp/hub_permission_closed', {
      'sessionId': 's1',
      'requestId': 'hub-perm-1',
      'by': 'key:other',
      'outcome': {'outcome': 'selected', 'optionId': 'once'},
    });
    await _settle(tester);
    expect(find.byKey(const Key('permission-card')), findsNothing);
    expect(_banner, findsNothing);
    expect(find.textContaining('Allowed once on another device'), findsOneWidget);

    agent.notify('_dev.boriken.canoa/answered', _answered({'how': 'person', 'via': 'page', 'device': 'phone', 'kind': 'allow_once'}));
    await _settle(tester);
    expect(find.textContaining('Allowed once on a phone'), findsOneWidget);
    expect(find.textContaining('Allowed once on another device'), findsNothing);
  });

  testWidgets('an answer given here says on the wire where, and stays under its step', (tester) async {
    final (agent, _, _) = await _waiting(tester);
    await _allow(tester);
    expect(agent.answerTo(7)!['result']['_meta']['dev.boriken.canoa/answer'], {'how': 'person', 'device': 'app'});

    agent.notify('_dev.boriken.canoa/answered', _answered({'how': 'person', 'via': 'app', 'device': 'app', 'kind': 'allow_once'}));
    await _settle(tester);
    final line = find.textContaining('You allowed this once · ');
    expect(line, findsOneWidget);
    // One call in the turn: the line stands under it and need not name it.
    expect(find.textContaining('Edit calc.js: '), findsNothing);
    expect(tester.getTopLeft(line).dy, greaterThan(tester.getTopLeft(find.textContaining('calc.js').first).dy));
  });

  testWidgets('a client that opens the conversation again reads who answered from the host: a browser, a rule, a hook', (tester) async {
    final (agent, _, _) = await _waiting(tester);
    agent.notify(r'$/cancel_request', {'requestId': 7});
    await _settle(tester);
    Future<void> record(Map<String, Object?> answered, {String outcome = 'once'}) async {
      agent.notify('_dev.boriken.canoa/answered', _answered(answered, outcome: outcome));
      await _settle(tester);
    }

    await record({'how': 'person', 'via': 'page', 'device': 'browser', 'name': 'Firefox', 'kind': 'allow_once'});
    expect(find.textContaining('Allowed once in Firefox'), findsOneWidget);
    await record({'how': 'person', 'via': 'extension', 'device': 'extension', 'name': 'Edge', 'kind': 'allow_once'});
    expect(find.textContaining('Allowed once in the Edge extension'), findsOneWidget);
    await record({'how': 'rule', 'via': 'app', 'device': 'app', 'rule': 'ledger', 'kind': 'allow_once'});
    expect(find.textContaining('Allowed once by a rule in ledger'), findsOneWidget);
    await record({'how': 'profile', 'via': 'host', 'name': 'guard', 'kind': 'reject_once'}, outcome: 'no');
    expect(find.textContaining('Denied by a hook of guard'), findsOneWidget);
    // What was said of the request the agent took back is past once the host says it was answered.
    expect(_banner, findsNothing);
  });

  testWidgets('a replayed browser answer names the browser even when this window uses the same browser', (tester) async {
    final previous = answerDevice;
    answerDevice = const AnswerDevice('browser', 'Edge');
    addTearDown(() => answerDevice = previous);
    final (agent, session, _) = await _waiting(tester);
    agent.notify(r'$/cancel_request', {'requestId': 7});
    await _settle(tester);
    agent.notify(answeredMethod, _answered({
      'how': 'person', 'via': 'page', 'device': 'browser', 'name': 'Edge', 'kind': 'allow_once',
    }));
    await _settle(tester);
    expect(session.answeredHere, isEmpty);
    expect(find.textContaining('Allowed once in Edge · '), findsOneWidget);
    expect(find.textContaining('You allowed this once'), findsNothing);
  });

  testWidgets('where a turn has several calls, each line names its own, the last one under the folded work too', (tester) async {
    final (agent, _, _) = await _waiting(tester);
    await _allow(tester);
    agent.update({'sessionUpdate': 'tool_call_update', 'toolCallId': 't1', 'status': 'completed'});
    agent.update({'sessionUpdate': 'tool_call', 'toolCallId': 't2', 'title': 'Edit sum.js', 'kind': 'edit', 'status': 'completed'});
    agent.notify('_dev.boriken.canoa/answered', _answered({'how': 'person', 'via': 'app', 'device': 'app', 'kind': 'allow_once'}));
    agent.notify('_dev.boriken.canoa/answered', _answered({'how': 'person', 'via': 'page', 'device': 'phone', 'kind': 'reject_once'}, outcome: 'no', call: 't2'));
    agent.reply(agent.prompts.single['id'], {'stopReason': 'end_turn'});
    await _settle(tester);
    expect(find.textContaining('Edit sum.js: Denied on a phone · '), findsOneWidget);
  });

  testWidgets('the words are in the person\'s language', (tester) async {
    final (agent, _, _) = await _waiting(tester, config: const CanoaConfig(language: 'es'));
    await tester.runAsync(agent.cut);
    await _settle(tester);
    expect(_said(tester), 'La conexión con Local terminó antes de que respondieras. No se envió ninguna respuesta y el archivo no cambió.');
    expect(find.text('Cerrar'), findsOneWidget);
  });
}
