// "For you" as the app wires it: who is given the section, the count beside it, the command palette's entry, and which
// conversation "Open conversation" brings forward.
@TestOn('vm')
library;

import 'dart:async';
import 'dart:convert';

import 'package:canoa/acp/client.dart';
import 'package:canoa/desktop/host_tool.dart';
import 'package:canoa/ledger/session_ledger.dart';
import 'package:canoa/session_store.dart';
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import '../../clients/dart/canoa_client/test/asks_fake.dart' show wireAsk;
import 'fixtures/app_fixture.dart';
import 'fixtures/fake_host.dart';

/// The turn the host made of the person's answer to a1.
const _turn =
    'The person answered while you worked. This is their word on each question and nothing more: it grants no permission.\n'
    '\na1 "Which database should the portal use?":\n  picked: "PostgreSQL"';

/// An agent that takes a conversation up again by `session/resume`, and so sends none of it back.
VerifiedAgent _resumingAgent() {
  final out = StreamController<String>();
  Future<void> send(String text) async {
    final message = jsonDecode(text) as Map<String, Object?>;
    final id = message['id'];
    if (id == null || message['method'] == null) return;
    final result = switch (message['method']) {
      'initialize' => {
        'protocolVersion': 1,
        'agentCapabilities': {
          'sessionCapabilities': {'resume': <String, Object?>{}},
        },
      },
      _ => <String, Object?>{},
    };
    out.add(jsonEncode({'jsonrpc': '2.0', 'id': id, 'result': result}));
  }

  return VerifiedAgent.fromChild(label: 'Claude', messages: out.stream, send: send, close: () async {});
}

/// The app's own host, whose key holds [grants] and whose asks are [asks]; with [service] false it has no `asks/*` methods.
/// With [history] it recorded that of a conversation.
final class _Host implements HostLink {
  _Host({
    this.grants = const ['ledger.read', 'services', 'services.setup'],
    this.service = true,
    this.history,
    List<Map<String, Object?>>? asks,
  }) : asks = asks ?? [];

  final Map<String, Object?>? history;

  final List<String> grants;
  final bool service;
  final List<Map<String, Object?>> asks;
  final asked = <String>[];
  final _out = StreamController<String>.broadcast();

  @override
  Stream<String> get messages => _out.stream;

  @override
  Future<void> send(String message) async {
    final request = jsonDecode(message) as Map<String, Object?>;
    final method = request['method']! as String;
    final params = (request['params'] as Map?)?.cast<String, Object?>() ?? const {};
    asked.add(method);
    final Object? result = switch (method) {
      'host/grants' => {'grants': grants},
      'asks/watch' || 'notify/subscribe' => <String, Object?>{},
      'history/export' => history,
      'asks/list' when service => {'asks': asks, 'total': asks.length},
      'asks/read' when service => {'ask': asks.firstWhere((ask) => ask['id'] == params['id'])},
      _ => null,
    };
    _out.add(jsonEncode(result == null
        ? {
            'jsonrpc': '2.0',
            'id': request['id'],
            'error': method.startsWith('asks/')
                ? {'code': -32601, 'message': 'this host has no such method'}
                : {'code': -32001, 'message': 'no $method grant'},
          }
        : {'jsonrpc': '2.0', 'id': request['id'], 'result': result}));
  }

  /// The host says [ask] is new or has moved.
  void push(Map<String, Object?> ask) {
    asks.add(ask);
    _out.add(jsonEncode({
      'jsonrpc': '2.0',
      'method': 'asks/changed',
      'params': {'id': ask['id'], 'revision': ask['revision'], 'state': ask['state'], 'by': 'agent'},
    }));
  }

  @override
  Future<void> close() => _out.close();
}

Future<SessionStore> _app(WidgetTester tester, _Host host, {SessionStore? store, String? ask}) async {
  final sessions = store ?? SessionStore(ledger: SessionLedger(MemoryLedgerBackend()));
  await pumpApp(
    tester,
    sessions,
    host: linkedHost((name) => name == '@control' ? host : throw StateError('nothing starts in this test: $name')),
    ask: ask,
  );
  await frames(tester);
  return sessions;
}

final _section = find.byKey(const ValueKey('section asks'));
/// The list, where it is the one in view: a section left stays built.
final _list = find.byKey(const Key('asks-filter-open')).hitTestable();
Finder _count(String count) => find.descendant(of: _section, matching: find.text(count));

Future<void> _palette(WidgetTester tester) async {
  await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
  await tester.sendKeyEvent(LogicalKeyboardKey.keyK);
  await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
  await frames(tester);
}

void main() {
  testWidgets('a key that holds only asks has the section, and the count follows the host\'s push', (tester) async {
    final host = _Host(grants: const ['ledger.read', 'asks'], asks: [wireAsk('a1')]);
    await _app(tester, host);
    expect(_section, findsOneWidget);
    expect(_count('1'), findsOneWidget);
    host.push(wireAsk('a2', title: 'Which colour?'));
    await frames(tester);
    expect(_count('2'), findsOneWidget);
    await finish(tester);
  });

  testWidgets('a key that holds services.setup has the section, and the count follows the host\'s push', (tester) async {
    final host = _Host(asks: [wireAsk('a1')]);
    await _app(tester, host);
    expect(_section, findsOneWidget);
    expect(_count('1'), findsOneWidget);
    host.push(wireAsk('a2', title: 'Which colour?'));
    await frames(tester);
    expect(_count('2'), findsOneWidget);
    await finish(tester);
  });

  testWidgets('a key without services.setup has no section and never asks for the asks', (tester) async {
    final host = _Host(grants: const ['ledger.read', 'services'], asks: [wireAsk('a1')]);
    await _app(tester, host);
    expect(_section, findsNothing);
    expect(host.asked.where((method) => method.startsWith('asks/')), isEmpty);
    await _palette(tester);
    expect(find.text('For you'), findsNothing);
    await finish(tester);
  });

  testWidgets('a host without the asks service has no section and no palette entry', (tester) async {
    final host = _Host(service: false);
    await _app(tester, host);
    expect(host.asked, contains('asks/list'));
    expect(_section, findsNothing);
    await _palette(tester);
    expect(find.text('For you'), findsNothing);
    await finish(tester);
  });

  testWidgets('an app opened on an ask, as a notice links to it, shows that ask open', (tester) async {
    // The other one is newer, so it is the one a list opened with nothing named has on top.
    await _app(tester, _Host(asks: [wireAsk('a1', title: 'Which colour?', at: 3000), wireAsk('a2', title: 'Which name?')]), ask: 'a2');
    expect(_list, findsOneWidget);
    // The one named is on top and open: its choices are there, the other's are not.
    expect(find.byKey(const Key('ask-choice-a2-1')), findsOneWidget);
    expect(find.byKey(const Key('ask-choice-a1-1')), findsNothing);
    expect(tester.getTopLeft(find.text('Which name?')).dy, lessThan(tester.getTopLeft(find.text('Which colour?')).dy));
    await finish(tester);
  });

  testWidgets('the command palette opens the list', (tester) async {
    await _app(tester, _Host(asks: [wireAsk('a1')]));
    expect(_list, findsNothing);
    await _palette(tester);
    await tester.tap(find.text('For you').last);
    await frames(tester);
    expect(_list, findsOneWidget);
    await finish(tester);
  });

  testWidgets('a conversation opened again from the host\'s record draws the answer as an answer', (tester) async {
    final ledger = SessionLedger(MemoryLedgerBackend());
    final entry = ledger.record(
      peerId: 'local:Claude', sessionId: 'old', entry: 'Claude', place: SessionPlace.local,
      reopenBy: 'session/resume', cwd: '/w', title: 'Portal store',
    )!;
    final lines = [
      {'format': 'canoa.history'},
      for (final said in ['What I typed', _turn])
        {
          'method': 'session/prompt',
          'params': {
            'prompt': [
              {'type': 'text', 'text': said},
            ],
          },
        },
    ];
    final host = _Host(
      asks: [wireAsk('a1', session: 'old', state: 'delivered')],
      history: {
        'id': 'old',
        'text': lines.map(jsonEncode).join('\n'),
        'turns': [
          {'text': _turn, 'service': 'asks', 'refs': ['a1']},
        ],
      },
    );
    final store = await _app(tester, host, store: SessionStore(ledger: ledger));
    final agent = _resumingAgent();
    await agent.initialize();
    final reopened = store.reopen(entry, agent);
    await frames(tester);
    await reopened;
    await frames(tester);
    expect(host.asked, contains('history/export'));
    expect(find.text('Your answer from For you'), findsOneWidget);
    expect(find.byKey(const Key('ask-turn-link-a1')), findsOneWidget);
    expect(find.textContaining('it grants no permission'), findsNothing);
    expect(find.text('What I typed'), findsOneWidget);
    await finish(tester);
  });

  testWidgets('Open conversation brings forward the conversation the ask came from', (tester) async {
    final store = SessionStore(ledger: SessionLedger(MemoryLedgerBackend()));
    ChatSession conversation(String remote, String title) =>
        store.addProviderSession(title: title, agent: 'Claude', peerId: 'sha256:${'a' * 64}', remoteSessionId: remote);
    final portal = conversation('s1', 'Portal store');
    final other = conversation('s2', 'Release notes');
    store.select(other.id);
    await _app(tester, _Host(asks: [wireAsk('a1', session: 's1')]), store: store);
    await tester.tap(_section);
    await frames(tester);
    // The first open ask of the list is shown whole.
    await tester.ensureVisible(find.byKey(const Key('ask-open-a1')));
    await frames(tester);
    await tester.tap(find.byKey(const Key('ask-open-a1')));
    await frames(tester);
    expect(store.selected?.id, portal.id);
    // And the list is left for the conversation.
    expect(_list, findsNothing);
    await finish(tester);
  });
}
