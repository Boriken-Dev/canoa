// The jar of a server the app signed in to is kept where the app keeps its secrets: the host's vault, through `secrets/set`, whose form
// the app answers itself with the value sealed to the host. The host here is a stand-in that asks the form as the real one does and
// opens what it is answered with, so the value is shown to reach it only as the host's own reader opens it.
@TestOn('vm')
library;

import 'dart:async';
import 'dart:convert';

import 'package:canoa/desktop/control_client.dart' show ControlFailed;
import 'package:canoa/net/cookie_vault.dart';
import 'package:canoa/secrets/secrets_host.dart';
import 'package:coqui_acp/secret.dart';
import 'package:coqui_acp_chat_ui/accounts.dart' show SealedSignInAsk;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' show SecretCardEnvironment;
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/fake_accounts.dart';

const _origin = 'http://localhost:4321';
const _jar = '__Host-canoa=session-token-zq9; extra=1';

/// The form of `secrets/set` as the host words it: the value, and the ways to keep it, the host's own store among them.
String _form({required bool offersStore}) => jsonEncode({
  'type': 'object',
  'properties': {
    'value': {'type': 'string', 'title': 'Value', 'writeOnly': true},
    'keep': {
      'type': 'string',
      'title': 'Keep it',
      'default': 'session',
      'oneOf': [
        {'const': 'session', 'title': 'Until this session ends'},
        if (offersStore) {'const': 'store', 'title': 'In the host\'s store'},
      ],
    },
  },
  'required': ['value'],
});

/// A host's secrets that keeps what it is set, asks the form for it and reads the answer as the host does.
final class _Secrets implements SecretsHost {
  _Secrets({this.offersStore = true});

  final bool offersStore;
  final kept = <String, String>{};
  final keeps = <String>[];
  final sets = <String>[];

  /// Make the next form refuse, as a host that cannot keep would.
  bool refuses = false;

  @override
  Future<void> switchEntry(String name, {required bool on}) async {}

  @override
  Future<String> reveal(String provider, String name) async {
    final value = kept['$provider/$name'];
    if (value == null) throw const ControlFailed(-32002, 'the host holds no such secret');
    return value;
  }

  @override
  Future<bool> forget(String provider, String name) async => kept.remove('$provider/$name') != null;

  @override
  SecretSet set({required String provider, required String name}) {
    final run = SecretSet(provider: provider, name: name);
    sets.add('$provider/$name');
    unawaited(() async {
      if (refuses) return run.fail('the host cannot keep that');
      final ends = await linkEnds();
      final now = DateTime.now().millisecondsSinceEpoch ~/ 1000;
      final context = AcpSecretContext(sessionId: 'secrets', requestId: 'canoa-secret-1', message: 'Set $name', schema: _form(offersStore: offersStore));
      final receiver = await AcpSecretReceiver.create(AcpSecretMethod.request, context, ends.host, ends.app.identity.prover.id, now);
      ends.app.identity.verifier.trust(ends.app.host);
      final environment = SecretCardEnvironment(
        prover: ends.app.identity.prover,
        verifier: ends.app.identity.verifier,
        expected: ends.app.host,
        host: 'Canoa',
      );
      final reply = await run.ask(SealedSignInAsk(AcpSecretRequestParams(context: context, recipient: receiver.recipient), environment));
      if (reply is! AcpSecretAccepted) return run.fail('not answered');
      // What the host reads: the plain answer, and the value only by opening what was sealed to it.
      final opened = await receiver.openValues(ends.hostVerifier, ends.app.identity.prover.id, reply.plain, reply.sealed, reply.auth, now);
      keeps.add('${opened.plain['keep']}');
      expect(jsonEncode(reply.toJson()), isNot(contains('session-token-zq9')), reason: 'the value does not cross in the clear');
      kept['$provider/$name'] = opened.secrets['value']!.text;
      run.complete();
    }());
    return run;
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => throw UnimplementedError('${invocation.memberName} is not used by the vault');
}

void main() {
  test('a jar is kept through the host\'s form, asking its own store to keep it, and read back by the same name', () async {
    final secrets = _Secrets();
    final vault = SecretsCookieVault(secrets);
    expect(await vault.load(_origin), isNull, reason: 'nothing kept yet');
    expect(await vault.save(_origin, _jar), isTrue);
    expect(secrets.sets, ['system/portal-cookies:$_origin']);
    expect(secrets.keeps, ['store'], reason: 'kept in the entry\'s own store, not for a session');
    expect(await vault.load(_origin), _jar);
    expect(await vault.load('http://localhost:1'), isNull, reason: 'a server\'s jar is its own');
  });

  test('a host with no store to offer is still asked, and keeps the value the way it does', () async {
    final secrets = _Secrets(offersStore: false);
    final vault = SecretsCookieVault(secrets, provider: 'form');
    expect(await vault.save(_origin, _jar), isTrue);
    expect(secrets.keeps, ['null'], reason: 'no way to keep was named: the host\'s default applies');
    expect(await vault.load(_origin), _jar);
  });

  test('forgetting takes it from the host', () async {
    final secrets = _Secrets();
    final vault = SecretsCookieVault(secrets);
    await vault.save(_origin, _jar);
    expect(await vault.save(_origin, null), isTrue);
    expect(secrets.kept, isEmpty);
    expect(await vault.load(_origin), isNull);
  });

  test('a host that cannot keep it says so and nothing is kept', () async {
    final secrets = _Secrets()..refuses = true;
    final vault = SecretsCookieVault(secrets);
    expect(await vault.save(_origin, _jar), isFalse);
    expect(secrets.kept, isEmpty);
  });
}
