// The request's card, the line under its step and each ending, at a window's width and at 360, light and dark: nothing
// overflows, and the folder, the host and (in the browser's extension) the mode are there. With CANOA_SAMPLES_DIR set each
// scene is also written as a picture.
import 'dart:async';
import 'dart:convert';

import 'package:canoa/acp/client.dart';
import 'package:canoa/client/client_mode.dart';
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/extension/tab_bridge.dart';
import 'package:canoa/main.dart';
import 'package:canoa/session_store.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/fake_tab_bridge.dart';
import 'fixtures/sample_render.dart' show samplesDir;

const _window = Size(1100, 760), _narrow = Size(360, 740);

final class _Agent {
  final incoming = StreamController<String>();
  final sent = <Map<String, dynamic>>[];

  Future<ChatSession> start(SessionStore store) async {
    final client = VerifiedAgent.fromChild(
      label: 'Claude',
      messages: incoming.stream,
      decider: store.askPermission,
      close: () async {},
      send: (line) async {
        final message = jsonDecode(line) as Map<String, dynamic>;
        sent.add(message);
        if (message['method'] == 'initialize') {
          say({'id': message['id'], 'result': {'protocolVersion': 1, 'agentCapabilities': <String, Object?>{}}});
        } else if (message['method'] == 'session/new') {
          say({
            'id': message['id'],
            'result': {
              'sessionId': 's1',
              'modes': {
                'currentModeId': 'default',
                'availableModes': [
                  {'id': 'default', 'name': 'Manual'},
                  {'id': 'acceptEdits', 'name': 'Accept edits'},
                ],
              },
            },
          });
        } else if (message['id'] != null && message['method'] != null && message['method'] != 'session/prompt') {
          say({'id': message['id'], 'result': <String, Object?>{}});
        }
      },
    );
    await client.initialize();
    final opened = await client.openSession(cwd: '/home/ana/projects/ledger');
    final session = store.addProviderSession(title: 'Fix the sums', agent: 'Claude', peerId: client.peerId, remoteSessionId: opened.id, cwd: '/home/ana/projects/ledger');
    store.attachVerifiedClient(session.id, client);
    store.applyOpened(session, opened);
    store.select(session.id);
    return session;
  }

  void say(Map<String, Object?> message) => incoming.add(jsonEncode({'jsonrpc': '2.0', ...message}));

  void notify(String method, Map<String, Object?> params) => say({'method': method, 'params': params});

  void update(Map<String, Object?> update) => notify('session/update', {'sessionId': 's1', 'update': update});

  void ask(Object id, {String call = 't1'}) {
    const title = 'Edit calc.js';
    update({'sessionUpdate': 'tool_call', 'toolCallId': call, 'title': title, 'kind': 'edit', 'status': 'pending'});
    say({
      'id': id,
      'method': 'session/request_permission',
      'params': {
        'sessionId': 's1',
        'toolCall': {
          'toolCallId': call,
          'title': title,
          'kind': 'edit',
          'rawInput': {'file_path': 'src/calc.js'},
          'content': [
            {
              'type': 'diff',
              'path': 'src/calc.js',
              'oldText': 'export function addNumbers(a, b) {\n  return a - b;\n}',
              'newText': 'export function addNumbers(a, b) {\n  return a + b;\n}',
            },
          ],
        },
        'options': [
          {'optionId': 'once', 'name': 'Allow once', 'kind': 'allow_once'},
          {'optionId': 'no', 'name': 'No', 'kind': 'reject_once'},
        ],
      },
    });
  }

  Object? get promptId => sent.where((message) => message['method'] == 'session/prompt').last['id'];
}

Future<void> _settle(WidgetTester tester) async {
  for (var i = 0; i < 3; i++) {
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 30)));
    await tester.pump(const Duration(milliseconds: 100));
    await tester.pump(Duration.zero);
  }
}

typedef _Scene = Future<void> Function(WidgetTester tester, _Agent agent, ChatSession session, SessionStore store);

Map<String, Object?> _answered(String call, Map<String, Object?> answered, {String option = 'once'}) => {
  'sessionId': 's1',
  'toolCallId': call,
  'at': DateTime.now().toUtc().toIso8601String(),
  'outcome': {'outcome': 'selected', 'optionId': option},
  'answered': answered,
};

/// Each state, by the name of its picture, and what is done to the waiting request to reach it.
final Map<String, _Scene> _scenes = {
  'card': (tester, agent, session, store) async {},
  'answered': (tester, agent, session, store) async {
    await tester.tap(find.byKey(const Key('permission-primary')));
    await _settle(tester);
    agent.notify('_dev.boriken.canoa/answered', _answered('t1', {'how': 'person', 'via': 'app', 'device': 'app', 'kind': 'allow_once'}));
    var n = 1;
    for (final (answered, option) in [
      ({'how': 'person', 'via': 'page', 'device': 'browser', 'name': 'Firefox', 'kind': 'allow_once'}, 'once'),
      ({'how': 'rule', 'via': 'app', 'device': 'app', 'rule': 'ledger', 'kind': 'allow_once'}, 'once'),
      ({'how': 'person', 'via': 'page', 'device': 'phone', 'kind': 'reject_once'}, 'no'),
    ]) {
      final call = 't${++n}';
      agent.update({'sessionUpdate': 'tool_call', 'toolCallId': call, 'title': 'Edit sum$n.js', 'kind': 'edit', 'status': 'completed'});
      agent.notify('_dev.boriken.canoa/answered', _answered(call, answered, option: option));
    }
    agent.update({'sessionUpdate': 'tool_call_update', 'toolCallId': 't1', 'status': 'completed'});
    agent.say({'id': agent.promptId, 'result': {'stopReason': 'end_turn'}});
    await _settle(tester);
  },
  // The same conversation with its folded work opened: each answer under its step.
  'answered_open': (tester, agent, session, store) async {
    await _scenes['answered']!(tester, agent, session, store);
    await tester.tap(find.textContaining('Worked for'));
    await _settle(tester);
    expect(find.textContaining('You allowed this once'), findsOneWidget);
    expect(find.textContaining('Allowed once in Firefox'), findsOneWidget);
    expect(find.textContaining('Allowed once by a rule in ledger'), findsOneWidget);
  },
  'withdrawn': (tester, agent, session, store) async {
    agent.say({'id': agent.promptId, 'result': {'stopReason': 'end_turn'}});
    await _settle(tester);
    expect(find.byKey(const Key('request-ending-again')), findsOneWidget);
  },
  'lost_before': (tester, agent, session, store) async {
    store.reconnect = (session) async {};
    await tester.runAsync(agent.incoming.close);
    await _settle(tester);
    expect(find.byKey(const Key('request-ending-reconnect')), findsOneWidget);
  },
  'lost_sent': (tester, agent, session, store) async {
    store.reconnect = (session) async {};
    await tester.tap(find.byKey(const Key('permission-primary')));
    await _settle(tester);
    await tester.runAsync(agent.incoming.close);
    await _settle(tester);
  },
  'timed_out': (tester, agent, session, store) async {
    agent.notify('_dev.boriken.canoa/approved', {'sessionId': 's1', 'toolCallId': 't1', 'by': 'window', 'outcome': 'refused'});
    await _settle(tester);
  },
};

Future<void> _draw(
  WidgetTester tester,
  String name,
  _Scene scene, {
  required Size size,
  required Brightness brightness,
  bool extension = false,
  String language = '',
  bool chat = false,
}) async {
  await tester.binding.setSurfaceSize(size);
  addTearDown(() => tester.binding.setSurfaceSize(null));
  // The chat alone follows the browser's light or dark.
  tester.platformDispatcher.platformBrightnessTestValue = brightness;
  addTearDown(tester.platformDispatcher.clearPlatformBrightnessTestValue);
  final store = SessionStore();
  final agent = _Agent();
  final session = await tester.runAsync(() => agent.start(store)) as ChatSession;
  if (chat) session.kind = SessionKind.chat;
  await tester.pumpWidget(CanoaApp(
    store: store,
    config: CanoaConfig(mode: brightness.name, language: language),
    mode: extension ? const ClientMode(chatOnly: true) : null,
    tabBridge: extension ? (FakeTabBridge(front: 1)..open(OpenTab(id: 1, title: 'Ledger', url: 'https://example.com/ledger'))) : null,
  ));
  await tester.pump();
  await tester.enterText(find.byType(TextField).last, 'Fix the sums');
  await tester.pump();
  await tester.tap(find.byTooltip('Send'));
  await _settle(tester);
  agent.ask(7);
  await _settle(tester);
  if (name == 'card') {
    expect(find.text('Manual'), findsOneWidget);
    expect(find.byKey(const Key('permission-place')), findsOneWidget);
    // A chat's folder is one the host made under a name nobody chose, which would push the host off a narrow card.
    final place = find.byKey(const Key('permission-place'));
    expect(find.descendant(of: place, matching: find.textContaining('ledger · ')), chat ? findsNothing : findsOneWidget);
    if (chat) expect(find.descendant(of: place, matching: find.text('Local')), findsOneWidget);
    if (extension) expect(find.byKey(const Key('option-mode')), findsOneWidget);
  }
  await scene(tester, agent, session, store);
  expect(tester.takeException(), isNull);
  if (samplesDir != null) {
    final width = size == _narrow ? '360' : 'wide';
    final file = [extension ? 'extension' : 'request', name, width, brightness.name, if (language.isNotEmpty) language].join('_');
    await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/$file.png'));
  }
}

void main() {
  setUp(() => answerDevice = const AnswerDevice('app'));
  tearDown(() => answerDevice = null);

  for (final MapEntry(key: name, value: scene) in _scenes.entries) {
    for (final brightness in Brightness.values) {
      testWidgets('$name, a window and 360 wide, ${brightness.name}: the window', (tester) async {
        await _draw(tester, name, scene, size: _window, brightness: brightness);
      });
      testWidgets('$name, a window and 360 wide, ${brightness.name}: 360', (tester) async {
        await _draw(tester, name, scene, size: _narrow, brightness: brightness);
      });
    }
  }

  for (final brightness in Brightness.values) {
    testWidgets("the extension's narrow panel says the folder, the host and the mode, ${brightness.name}", (tester) async {
      answerDevice = const AnswerDevice('extension', 'Edge');
      await _draw(tester, 'card', _scenes['card']!, size: _narrow, brightness: brightness, extension: true);
    });
  }

  testWidgets("a chat's card names the host alone", (tester) async {
    await _draw(tester, 'card', _scenes['card']!, size: _narrow, brightness: Brightness.light, chat: true);
  });

  testWidgets('the longest words fit at 360 in Spanish', (tester) async {
    await _draw(tester, 'lost_sent', _scenes['lost_sent']!, size: _narrow, brightness: Brightness.dark, language: 'es');
  });
}
