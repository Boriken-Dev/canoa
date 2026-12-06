// The control channel's client when the host's link ends while a request is still being sent.
@TestOn('vm')
library;

import 'dart:async';
import 'dart:convert';

import 'package:canoa/desktop/control_client.dart';
import 'package:canoa/desktop/host_tool.dart';
import 'package:flutter_test/flutter_test.dart';

/// A link the host ends during a send: the end is heard before the send returns.
final class _EndsDuringSend implements HostLink {
  final _out = StreamController<String>();

  @override
  Stream<String> get messages => _out.stream;

  @override
  Future<void> send(String message) async {
    unawaited(_out.close());
    await Future<void>.delayed(const Duration(milliseconds: 5));
  }

  @override
  Future<void> close() async {}
}

/// A link that keeps what it was sent and never answers.
final class _Keeps implements HostLink {
  final sent = <Map<String, Object?>>[];
  final _out = StreamController<String>();

  @override
  Stream<String> get messages => _out.stream;

  @override
  Future<void> send(String message) async => sent.add(jsonDecode(message) as Map<String, Object?>);

  @override
  Future<void> close() async {}
}

void main() {
  test('a link that ends while a request is being sent fails that request, and nothing else is thrown', () async {
    final client = ControlClient(_EndsDuringSend());
    await expectLater(client.call('accounts/list'), throwsA(isA<StateError>()));
    // An error nobody was listening for surfaces on a later turn, and fails the test then.
    await Future<void>.delayed(const Duration(milliseconds: 50));
    expect(client.over, isTrue);
  });

  test('a method whose answer carries descriptions names the language the person reads, and no other method does', () async {
    final link = _Keeps();
    final client = ControlClient(link, timeout: const Duration(milliseconds: 20), language: () => 'es-PR');
    for (final method in ['accounts/providers', 'speech/voices', 'sessions/running']) {
      await client.call(method, {'language': ?(method == 'speech/voices' ? 'it' : null)}).then((_) {}, onError: (Object _) {});
    }
    Map<String, Object?> params(int at) => (link.sent[at]['params'] as Map).cast<String, Object?>();
    expect(params(0), {'language': 'es-PR'});
    expect(params(1), {'language': 'it', 'words_language': 'es-PR'});
    expect(params(2), isEmpty);
    await client.close();
  });
}
