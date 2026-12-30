// An answer that cannot be read is not a server that cannot be reached, and the developer is told what kind of fault it was.
import 'dart:async';

import 'package:caney/sign_in.dart';
import 'package:caney_access/caney_access.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';

import 'host.dart';

/// What [debugPrint] says while [run] goes.
Future<List<String>> _lines(Future<void> Function() run) async {
  final lines = <String>[];
  final before = debugPrint;
  debugPrint = (message, {wrapWidth}) => lines.add(message ?? '');
  try {
    await run();
  } finally {
    debugPrint = before;
  }
  return lines;
}

const _unreadable = 'SignInDenied(unreadable, ended: false)';

Matcher _says(String text) =>
    isA<Object>().having((a) => a.toString(), 'text', text);

void main() {
  group('a reply that is not in the shape', () {
    test('is unreadable at a step, and the field is named', () async {
      final host = Host()
        ..on[SignInCall.password] = () => {
          'kind': 'refused',
          'reason': 7,
          'token': 'secret-token',
        };
      final kept = Kept(host);
      final lines = await _lines(() async {
        expect(
          await kept.backend.password('alice', 'hunter2'),
          _says(_unreadable),
        );
      });
      expect(lines, [
        'AccessSignIn: password: a reply that cannot be read: the sign-in reply has no text `reason`',
      ]);
    });

    test('is unreadable at the first question', () async {
      final host = Host()..on[SignInCall.offer] = () => {'kind': 'perhaps'};
      final lines = await _lines(() async {
        await expectLater(
          Kept(host).backend.offer(),
          throwsA(_says(_unreadable)),
        );
      });
      expect(lines, hasLength(1));
      expect(lines.single, isNot(contains('perhaps')));
    });

    test('is unreadable at the challenge', () async {
      final host = Host()
        ..on[SignInCall.passkeyChallenge] = () => {'options': 7};
      final lines = await _lines(() async {
        expect(await Kept(host).backend.passkey(Device()), _says(_unreadable));
      });
      expect(lines.single, startsWith('AccessSignIn: passkey_challenge: '));
    });
  });

  group('passkey options', () {
    Future<List<String>> read(String text) {
      final host = Host()
        ..on[SignInCall.passkeyChallenge] = () => challenge(text: text);
      final device = Device();
      return _lines(() async {
        expect(
          await Kept(host).backend.passkey(device),
          _says(_unreadable),
          reason: text,
        );
        expect(device.requests, isEmpty);
      });
    }

    test('with members this app does not carry name them all', () async {
      expect(
        await read(
          '{"challenge":"AAAA","mediation":"secret-a","x":"secret-b"}',
        ),
        [
          'AccessSignIn: passkey_challenge: the options cannot be read: '
              'The request has members this app does not carry: mediation, x.',
        ],
      );
    });

    test('with extensions it does not carry name them', () async {
      expect(
        await read(
          '{"challenge":"AAAA","extensions":{"appid":"secret","prf":{},"credProps":true}}',
        ),
        [
          'AccessSignIn: passkey_challenge: the options cannot be read: '
              'The request asks for extensions this app does not carry: appid, prf.',
        ],
      );
    });

    test('that are not JSON are not quoted', () async {
      final lines = await read('secret-not-json{');
      expect(lines.single, isNot(contains('secret')));
      expect(lines.single, contains('not JSON'));
    });

    test('that are no object are unreadable', () async {
      expect((await read('[1]')).single, contains('not a JSON object'));
    });

    test(
      'with only extensions a sign-in does without ask the device',
      () async {
        final host = Host()..on[SignInCall.passkey] = done;
        host.on[SignInCall.passkeyChallenge] = () => challenge(
          text: '{"challenge":"AAAA","extensions":{"credProps":true,"appidExclude":"x","uvm":true}}',
        );
        final device = Device();
        expect(await Kept(host).backend.passkey(device), isA<SignInDone>());
        expect(device.requests, hasLength(1));
      },
    );
  });

  group('no reply', () {
    for (final (thrown, kind) in <(Object, String)>[
      (TimeoutException('secret'), 'TimeoutException'),
      (StateError('secret'), 'StateError'),
    ]) {
      test('is unreachable, and only the kind $kind is told', () async {
        final host = Host()..on[SignInCall.proxy] = () => throw thrown;
        final kept = Kept(host);
        final lines = await _lines(() async {
          expect(
            await kept.backend.proxy(),
            _says('SignInDenied(unreachable, ended: false)'),
          );
        });
        expect(lines, ['AccessSignIn: proxy: no reply ($kind)']);
      });
    }

    test('at the first question too', () async {
      final host = Host()
        ..on[SignInCall.offer] = () => throw TimeoutException('secret');
      final lines = await _lines(() async {
        await expectLater(
          Kept(host).backend.offer(),
          throwsA(isA<TimeoutException>()),
        );
      });
      expect(lines, ['AccessSignIn: offer: no reply (TimeoutException)']);
    });
  });

  group('the address', () {
    test('in other letters is stated in ASCII', () async {
      final host = Host()
        ..on[SignInCall.passkeyChallenge] = challenge
        ..on[SignInCall.passkey] = done;
      final device = Device();
      final backend = AccessSignIn(
        address: Uri.parse('https://Bücher.example:8443/app/'),
        send: host.send,
        onDone: (_) {},
      );
      await backend.passkey(device);
      expect(
        device.requests.single.origin,
        'https://xn--bcher-kva.example:8443',
      );
    });

    for (final address in [
      'ftp://alice:secret-word@host.example/',
      'host.example/secret-word',
      'https:///secret-word',
      'https://alice:secret-word@bad%20host/',
    ]) {
      test('that cannot be used is an error without it: $address', () {
        Object? thrown;
        try {
          AccessSignIn(
            address: Uri.parse(address),
            send: Host().send,
            onDone: (_) {},
          );
        } on Object catch (error) {
          thrown = error;
        }
        expect(thrown, isA<ArgumentError>());
        expect('$thrown', isNot(contains('secret-word')));
        expect('$thrown', isNot(contains('alice')));
      });
    }
  });
}
