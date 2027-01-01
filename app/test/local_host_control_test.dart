// The session list the panel keeps in the Canoa on this computer, over the extension's worker: the control channel's requests go
// to the bridge one by one and its answers come back matched by number, with a refusal kept as the host's own error.
import 'dart:async';
import 'dart:convert';

import 'package:canoa/desktop/control_client.dart';
import 'package:canoa/extension/local_host.dart';
import 'package:canoa/extension/local_host_control.dart';
import 'package:canoa/ledger/host_ledger_backend.dart';
import 'package:canoa_client/asks/asks_host.dart';
import 'package:canoa_client/asks/asks_model.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/asks_fixture.dart' show wireAsk;

base class _Worker implements LocalHostBridge {
  final asked = <(String, Map<String, Object?>)>[];
  final records = <String, Object?>{};

  @override
  Future<Object?> control(String method, Map<String, Object?> params) async {
    asked.add((method, params));
    switch (method) {
      case 'ledger/put':
        records['${params['id']}'] = params['record'];
        return {'ok': true};
      case 'ledger/list':
        return {
          'records': [for (final entry in records.entries) {'id': entry.key, 'record': entry.value}],
        };
      case 'host/restart':
        throw Exception('the host refused: not granted (-32001)');
      case 'config/read':
        throw const LocalHostRefused(-32001, 'this key has no hosting grant');
      default:
        return {};
    }
  }

  @override
  Future<LocalHostView> status() => throw UnimplementedError();
  @override
  Future<LocalHostView> start() => throw UnimplementedError();
  @override
  Future<LocalHostView> pair(String pin) => throw UnimplementedError();
  @override
  Future<LocalHostView> unpair() => throw UnimplementedError();
}

final class _Watching extends _Worker implements LocalHostPushes {
  final languages = <String?>[];
  final watched = StreamController<String>();
  final subscribed = Completer<void>();
  LocalHostRefused? refusal;
  bool lateHello = false;

  @override
  Future<Object?> control(String method, Map<String, Object?> params) async => switch (method) {
    'asks/list' => {'asks': []},
    'asks/read' => {'ask': wireAsk(params['id'] as String)},
    _ => super.control(method, params),
  };

  @override
  Future<Stream<String>> watch(String? language) async {
    if (lateHello) throw const LocalHostRefused(-32000, 'The host on this computer did not answer in time');
    if (refusal case final refused?) throw refused;
    languages.add(language);
    if (!subscribed.isCompleted) subscribed.complete();
    return watched.stream;
  }
}

void main() {
  test('the panel subscribes again after a native hello timeout and receives pushes', () async {
    final worker = _Watching()..lateHello = true;
    final control = localHostControl(worker);
    final model = AsksModel(ControlAsksHost(control));
    try {
      await model.start();
      expect(model.loaded, isTrue, reason: 'the list can answer even though the watch failed');
      expect(worker.languages, isEmpty);
      worker.lateHello = false;
      await worker.subscribed.future.timeout(const Duration(seconds: 3));
      expect(worker.languages, [null]);
      final received = Completer<void>();
      model.addListener(() {
        if (model['a1'] != null && !received.isCompleted) received.complete();
      });
      worker.watched.add(jsonEncode({'jsonrpc': '2.0', 'method': 'asks/changed', 'params': {'id': 'a1', 'revision': 1}}));
      await received.future.timeout(const Duration(seconds: 3));
    } finally {
      model.dispose();
      await control.close();
      unawaited(worker.watched.close());
    }
  });

  test('a control client over the worker gets each answer by its number, and a refusal as an error', () async {
    final worker = _Worker();
    final client = await localHostControl(worker).ready();
    expect(await client.call('ledger/put', {'id': 'a', 'record': {'title': 'one'}}), {'ok': true});
    final listed = await client.call('ledger/list', {}) as Map;
    expect(jsonEncode(listed), contains('"id":"a"'));
    await expectLater(client.call('host/restart', {}), throwsA(isA<ControlFailed>().having((e) => e.message, 'message', contains('not granted'))));
    expect(worker.asked.map((call) => call.$1), ['ledger/put', 'ledger/list', 'host/restart']);
    await client.close();
  });

  test('a refusal the host made keeps its code, so a key without a grant reads as one and a failure of the worker as another', () async {
    final client = await localHostControl(_Worker()).ready();
    await expectLater(
      client.call('config/read', {}),
      throwsA(isA<ControlFailed>().having((e) => e.code, 'code', -32001).having((e) => e.message, 'message', 'this key has no hosting grant')),
    );
    await expectLater(client.call('host/restart', {}), throwsA(isA<ControlFailed>().having((e) => e.code, 'code', -32000)));
    await client.close();
  });

  test('an asks/watch subscription is one link of the worker\'s: its pushes come out, and its end ends the control link', () async {
    final worker = _Watching();
    final client = await localHostControl(worker).ready();
    final heard = <String>[];
    client.pushes.listen((push) => heard.add(push.method));
    await client.call('asks/watch', {});
    await client.call('asks/watch', {});
    expect(worker.languages, [null]);
    worker.watched.add(jsonEncode({'jsonrpc': '2.0', 'method': 'asks/changed', 'params': {'id': 'a1', 'revision': 2}}));
    await Future<void>.delayed(Duration.zero);
    expect(heard, ['asks/changed']);
    await worker.watched.close();
    await client.ended.timeout(const Duration(seconds: 5));
    await client.close();
  });

  test('a refused subscription is the host\'s refusal, and the link goes on', () async {
    final worker = _Watching()..refusal = const LocalHostRefused(-32001, 'this key has no asks grant');
    final client = await localHostControl(worker).ready();
    await expectLater(client.call('asks/watch', {}), throwsA(isA<ControlFailed>().having((e) => e.code, 'code', -32001)));
    expect(await client.call('ledger/put', {'id': 'a', 'record': <String, Object?>{}}), {'ok': true});
    await client.close();
  });

  test('the panel\'s session list is written to the host and read back from it', () async {
    final worker = _Worker();
    final backend = HostLedgerBackend.over(localHostControl(worker));
    await backend.write(jsonEncode({
      'sessions': [
        {'peerId': 'sha256:aa', 'sessionId': 's1', 'title': 'a session'},
      ],
    }));
    expect(worker.asked.any((call) => call.$1 == 'ledger/put'), isTrue);
    final read = await backend.read();
    expect(read, contains('a session'));
  });
}
