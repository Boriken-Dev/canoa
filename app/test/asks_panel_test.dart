// "For you" in the extension's side panel: the chat-only app lists and answers the asks of the Canoa on this computer through the
// worker, as far as the browser's key is granted it.
@TestOn('vm')
library;

import 'dart:async';
import 'dart:convert';

import 'package:canoa/client/client_mode.dart';
import 'package:canoa/extension/local_host.dart';
import 'package:canoa/ledger/session_ledger.dart';
import 'package:canoa/session_store.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import '../../clients/dart/canoa_client/test/asks_fake.dart' show wireAsk;
import 'fixtures/app_fixture.dart';

/// The extension's worker over a host that grants [grants] and keeps [asks].
final class _Worker implements LocalHostBridge, LocalHostPushes {
  _Worker({required this.grants, List<Map<String, Object?>>? asks}) : asks = asks ?? [];

  final List<String> grants;
  final List<Map<String, Object?>> asks;
  final asked = <(String, Map<String, Object?>)>[];
  final watches = <StreamController<String>>[];

  Iterable<String> get methods => asked.map((each) => each.$1);

  @override
  Future<LocalHostView> status() async => LocalHostView.fromJson(jsonEncode({'state': 'running', 'paired': true, 'host': {'name': 'Canoa', 'entries': <Object?>[]}}));
  @override
  Future<LocalHostView> start() => status();
  @override
  Future<LocalHostView> pair(String pin) => status();
  @override
  Future<LocalHostView> unpair() => status();

  @override
  Future<Object?> control(String method, Map<String, Object?> params) async {
    asked.add((method, params));
    switch (method) {
      case 'host/grants':
        return {'grants': grants};
      case 'ledger/list':
        return {'records': <Object?>[]};
      case 'asks/list':
        return {'asks': asks, 'total': asks.length};
      case 'asks/read':
        return {'ask': asks.firstWhere((ask) => ask['id'] == params['id'])};
      case 'asks/answer':
        final at = asks.indexWhere((ask) => ask['id'] == params['id']);
        asks[at] = {...asks[at], 'state': 'answered', 'revision': (params['revision']! as int) + 1};
        return {'ask': asks[at]};
      default:
        throw const LocalHostRefused(-32601, 'this host has no such method');
    }
  }

  @override
  Future<Stream<String>> watch(String? language) async {
    if (!grants.contains('asks') && !grants.contains('services.setup')) {
      throw const LocalHostRefused(-32001, 'this key has no asks grant');
    }
    final watch = StreamController<String>();
    watches.add(watch);
    return watch.stream;
  }

  /// The host says [ask] is new or has moved.
  void push(Map<String, Object?> ask) {
    asks.add(ask);
    watches.last.add(jsonEncode({
      'jsonrpc': '2.0',
      'method': 'asks/changed',
      'params': {'id': ask['id'], 'revision': ask['revision'], 'state': ask['state'], 'by': 'agent'},
    }));
  }
}

Future<void> _panel(WidgetTester tester, _Worker worker) async {
  await pumpApp(tester, SessionStore(), mode: const ClientMode(chatOnly: true), localHost: worker);
  await frames(tester);
}

void main() {
  testWidgets('the panel lists the open asks and answers one with only the asks grant', (tester) async {
    final worker = _Worker(grants: const ['asks'], asks: [wireAsk('a1', title: 'Which database?')]);
    await _panel(tester, worker);
    expect(find.text('For you'), findsOneWidget);
    // A lone row is a node of its own to a screen reader, not part of the heading above it.
    final semantics = tester.ensureSemantics();
    expect(tester.getSemantics(find.byKey(const ValueKey('rail-ask a1'))).label, allOf(startsWith('Which database?'), isNot(contains('For you'))));
    semantics.dispose();
    await tester.tap(find.byKey(const ValueKey('rail-ask a1')));
    await frames(tester);
    expect(find.byKey(const Key('asks-page')), findsOneWidget);
    await tester.tap(find.byKey(const Key('ask-choice-a1-2')));
    await frames(tester);
    await tester.tap(find.byKey(const Key('ask-send-a1')));
    await frames(tester);
    final answers = worker.asked.where((each) => each.$1 == 'asks/answer').map((each) => each.$2).toList();
    expect(answers, [
      {'id': 'a1', 'revision': 1, 'choices': ['2']},
    ]);
    await finish(tester);
  });

  testWidgets('a push over the worker\'s link brings a new ask into the list with only the asks grant', (tester) async {
    final worker = _Worker(grants: const ['asks'], asks: [wireAsk('a1')]);
    await _panel(tester, worker);
    expect(worker.watches, hasLength(1));
    worker.push(wireAsk('a2', title: 'Which colour?'));
    await frames(tester);
    expect(find.byKey(const ValueKey('rail-ask a2')), findsOneWidget);
    await finish(tester);
  });

  testWidgets('a panel narrow enough for a drawer counts what waits on the drawer\'s button', (tester) async {
    final worker = _Worker(grants: const ['asks'], asks: [wireAsk('a1')]);
    await pumpApp(
      tester,
      SessionStore(ledger: SessionLedger(MemoryLedgerBackend())),
      mode: const ClientMode(chatOnly: true),
      localHost: worker,
      size: const Size(380, 800),
    );
    await frames(tester);
    expect(find.descendant(of: find.byType(Badge), matching: find.text('1')), findsOneWidget);
    await tester.tap(find.byTooltip('Sessions'));
    await frames(tester);
    await tester.tap(find.byKey(const ValueKey('rail-ask a1')));
    await frames(tester);
    expect(find.byKey(const Key('asks-page')), findsOneWidget);
    await finish(tester);
  });

  testWidgets('a key holding services.setup today keeps listing and watching asks', (tester) async {
    final worker = _Worker(grants: const ['services.setup'], asks: [wireAsk('a1')]);
    await _panel(tester, worker);
    expect(find.byKey(const ValueKey('rail-ask a1')), findsOneWidget);
    expect(worker.watches, hasLength(1));
    await finish(tester);
  });

  testWidgets('a key without asks or services.setup shows none and never asks for them', (tester) async {
    final worker = _Worker(grants: const ['ledger.read', 'ledger.write'], asks: [wireAsk('a1')]);
    await _panel(tester, worker);
    expect(find.text('For you'), findsNothing);
    expect(worker.methods.where((method) => method.startsWith('asks/')), isEmpty);
    await finish(tester);
  });
}
