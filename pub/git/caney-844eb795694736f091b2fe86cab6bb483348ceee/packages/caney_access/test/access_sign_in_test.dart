// AccessSignIn call by call, over a stand-in host.
import 'dart:async';
import 'dart:convert';

import 'package:caney/sign_in.dart';
import 'package:caney_access/caney_access.dart';
import 'package:flutter_test/flutter_test.dart';

import 'host.dart';

typedef Call = Future<SignInAnswer> Function(
  AccessSignIn backend,
  Device device,
);

/// Every step of a sign-in, by the call whose reply ends it.
final Map<String, Call> steps = {
  SignInCall.password: (b, _) => b.password('alice', 'hunter2'),
  SignInCall.code: (b, _) => b.code('123456', recovery: false),
  SignInCall.recoveryCode: (b, _) => b.code('abcd-efgh', recovery: true),
  SignInCall.certificate: (b, _) => b.certificate(),
  SignInCall.accessKey: (b, _) => b.accessKey('the-key'),
  SignInCall.account: (b, _) => b.account('alice'),
  SignInCall.proxy: (b, _) => b.proxy(),
  SignInCall.passkeyChallenge: (b, device) => b.passkey(device),
  SignInCall.passkey: (b, device) => b.passkey(device),
};

/// A host that answers [call] with [reply], with the challenge a passkey needs first.
Host answering(String call, FutureOr<Object?> Function() reply) {
  final host = Host();
  if (call == SignInCall.passkey) {
    host.on[SignInCall.passkeyChallenge] = challenge;
  }
  host.on[call] = reply;
  return host;
}

/// A matcher of an answer by its text, which holds all it carries.
Matcher says(SignInAnswer answer) =>
    isA<SignInAnswer>().having((a) => a.toString(), 'text', answer.toString());

void main() {
  group('done', () {
    for (final MapEntry(key: call, value: step) in steps.entries) {
      test('at $call is kept before it is answered', () async {
        final host = answering(call, () => done({'ticket': 1}));
        final kept = Kept(host);
        final keeping = Completer<void>();
        kept.before = () => keeping.future;
        SignInAnswer? answer;
        final running = step(kept.backend, Device()).then((a) => answer = a);
        await pumpEventQueue();
        expect(answer, isNull);
        keeping.complete();
        await running;
        expect(answer, isA<SignInDone>());
        expect(kept.kept, [
          {'ticket': 1},
        ]);
      });
    }

    test('at the first question answers no offer, after keeping', () async {
      final host = answering(SignInCall.offer, () => done('session'));
      final kept = Kept(host);
      expect(await kept.backend.offer(), isNull);
      expect(kept.kept, ['session']);
    });

    test('with no data keeps null', () async {
      final kept = Kept(answering(SignInCall.proxy, done));
      expect(await kept.backend.proxy(), isA<SignInDone>());
      expect(kept.kept, [null]);
    });

    test(
      'that cannot be kept is an Error of a step, which reads as failed',
      () async {
        final host = answering(SignInCall.proxy, () => done('secret-session'))
          ..on[SignInCall.startAgain] = () => null;
        final kept = Kept(host);
        for (final Object thrown in [
          Exception('secret-session'),
          StateError('secret-session'),
        ]) {
          kept.before = () => throw thrown;
          await expectLater(
            kept.backend.proxy(),
            throwsA(
              isA<StateError>().having(
                (e) => e.toString(),
                'text',
                isNot(contains('secret')),
              ),
            ),
          );
          await pumpEventQueue();
          expect(host.calls.last, SignInCall.startAgain);
        }
      },
    );

    test(
      'that cannot be kept at the first question is refused as failed',
      () async {
        final kept = Kept(
          answering(SignInCall.offer, () => done('secret-session')),
        );
        kept.before = () => throw Exception('disk full');
        await expectLater(
          kept.backend.offer(),
          throwsA(
            isA<SignInDenied>().having((d) => d.reason, 'reason', 'failed'),
          ),
        );
      },
    );
  });

  group('more', () {
    test('is an offer as the host said it', () async {
      final host = answering(
        SignInCall.offer,
        () => more(
          ['password', 'retina_scan', 'totp'],
          next: true,
          endsInS: 90,
          setup: 'allowed',
          certificate: false,
        ),
      );
      final offer = (await Kept(
        host,
        passwordLabel: 'Passphrase',
        passwordTab: 'By passphrase',
      ).backend.offer())!;
      expect(offer.methods, ['password', 'retina_scan', 'totp']);
      expect(offer.next, isTrue);
      expect(offer.endsIn, const Duration(seconds: 90));
      expect(offer.setup, SignInSetup.allowed);
      expect(offer.certificate, isFalse);
      expect(offer.passwordLabel, 'Passphrase');
      expect(offer.passwordTab, 'By passphrase');
    });

    test('with nothing but methods says nothing more', () async {
      final host = answering(SignInCall.offer, () => more(['password']));
      final offer = (await Kept(host).backend.offer())!;
      expect(offer.next, isFalse);
      expect(offer.endsIn, isNull);
      expect(offer.setup, isNull);
      expect(offer.certificate, isNull);
      expect(offer.passwordLabel, isNull);
    });

    test('reads the words of setup, and none for another', () async {
      for (final (word, setup) in [
        ('allowed', SignInSetup.allowed),
        ('administrator', SignInSetup.administrator),
        ('by_post', null),
      ]) {
        final host = answering(
          SignInCall.offer,
          () => more(['totp'], setup: word),
        );
        expect((await Kept(host).backend.offer())!.setup, setup, reason: word);
      }
    });

    for (final MapEntry(key: call, value: step) in steps.entries) {
      test('at $call goes on with the offer', () async {
        final host = answering(call, () => more(['totp'], next: true));
        final answer = await step(Kept(host).backend, Device());
        expect(
          answer,
          isA<SignInMore>().having((m) => m.offer.methods, 'methods', ['totp']),
        );
      });
    }
  });

  group('refused', () {
    final replies = <Map<String, Object?>, SignInAnswer>{
      refused('failed'): const SignInDenied('failed'),
      refused('banned', ended: true): const SignInDenied('banned', ended: true),
      refused('unavailable', againInS: 30): const SignInHeld(
        30,
        reason: 'unavailable',
      ),
      refused('too_many_attempts', ended: true, againInS: 60): const SignInHeld(
        60,
        reason: 'too_many_attempts',
        ended: true,
      ),
      refused('ended', againInS: 0): const SignInHeld(0, reason: 'ended'),
    };

    for (final MapEntry(key: call, value: step) in steps.entries) {
      test('at $call is the answer', () async {
        for (final MapEntry(key: reply, value: answer) in replies.entries) {
          final kept = Kept(answering(call, () => reply));
          expect(await step(kept.backend, Device()), says(answer));
          expect(kept.kept, isEmpty);
        }
      });
    }

    test('at the first question is thrown', () async {
      for (final MapEntry(key: reply, value: answer) in replies.entries) {
        final kept = Kept(answering(SignInCall.offer, () => reply));
        await expectLater(kept.backend.offer(), throwsA(says(answer)));
      }
    });
  });

  group('no reply, or one that cannot be read', () {
    final lost = <String, Object? Function()>{
      'an exception of the sender': () => throw TimeoutException('slow'),
      'an error of the sender': () => throw StateError('closed'),
    };
    final odd = <String, Object? Function()>{
      'no reply at all': () => null,
      'a reply of no known kind': () => {'kind': 'perhaps'},
      'a field of another type': () => {'kind': 'refused', 'reason': 7},
    };
    final ways = {...lost, ...odd};

    for (final MapEntry(key: call, value: step) in steps.entries) {
      test('at $call is unreachable, or unreadable', () async {
        for (final MapEntry(key: way, value: reply) in ways.entries) {
          final kept = Kept(answering(call, reply));
          expect(
            await step(kept.backend, Device()),
            says(
              SignInDenied(
                lost.containsKey(way) ? 'unreachable' : 'unreadable',
              ),
            ),
            reason: way,
          );
          expect(kept.kept, isEmpty);
        }
      });
    }

    test('at the first question is thrown', () async {
      final failure = TimeoutException('slow');
      final kept = Kept(answering(SignInCall.offer, () => throw failure));
      await expectLater(kept.backend.offer(), throwsA(same(failure)));
      final other = Kept(
        answering(SignInCall.offer, () => {'kind': 'perhaps'}),
      );
      await expectLater(
        other.backend.offer(),
        throwsA(
          isA<SignInDenied>().having((d) => d.reason, 'reason', 'unreadable'),
        ),
      );
    });

    test('keeps the token, and the same step can be tried again', () async {
      final host = Host();
      final kept = Kept(host);
      host.on[SignInCall.password] = () =>
          more(['totp'], next: true, token: 'waiting');
      await kept.backend.password('alice', 'hunter2');
      for (final reply in ways.values) {
        host.on[SignInCall.code] = reply;
        await kept.backend.code('123456', recovery: false);
      }
      host.on[SignInCall.code] = done;
      expect(
        await kept.backend.code('123456', recovery: false),
        isA<SignInDone>(),
      );
      expect(host.last, {'code': '123456', 'token': 'waiting'});
    });
  });

  group('what is sent', () {
    test('a password with its account', () async {
      final host = answering(SignInCall.password, done);
      await Kept(host).backend.password('alice', 'hunter2');
      expect(host.last, {'name': 'alice', 'password': 'hunter2'});
    });

    test('a password with no account names none', () async {
      final host = answering(SignInCall.password, done);
      await Kept(host).backend.password('', 'hunter2');
      expect(host.last, {'password': 'hunter2'});
    });

    test('an app\'s own step goes with the same token', () async {
      final host = Host();
      final kept = Kept(host);
      host.on[SignInCall.password] = () =>
          more(['totp'], next: true, token: 'waiting');
      host.on['enrol'] = done;
      await kept.backend.password('alice', 'hunter2');
      await kept.backend.client.step('enrol');
      expect(host.last, {'token': 'waiting'});
    });

    test('start again tells the host', () async {
      final host = answering(SignInCall.startAgain, () => null);
      await Kept(host).backend.startAgain();
      expect(host.calls, [SignInCall.startAgain]);
    });
  });

  group('a passkey', () {
    Host signing({Map<String, Object?>? first}) {
      final host = Host();
      host.on[SignInCall.passkeyChallenge] = () =>
          first ?? challenge(handle: 'h-1');
      host.on[SignInCall.passkey] = done;
      return host;
    }

    test(
      'is asked of the device for the site of the app\'s own server',
      () async {
        final host = signing();
        final device = Device();
        expect(await Kept(host).backend.passkey(device), isA<SignInDone>());
        final request = device.requests.single;
        expect(request.origin, 'https://host.example:8443');
        expect(request.challenge, 'AAAA');
        expect(request.rpId, 'host.example');
        expect(request.allowCredentials, ['BBBB']);
        expect(request.userVerification, 'required');
        expect(request.timeout, const Duration(seconds: 60));
        expect(host.calls, [SignInCall.passkeyChallenge, SignInCall.passkey]);
        expect(host.requests.first.body, isEmpty);
        expect(host.last['handle'], 'h-1');
        expect(jsonDecode(host.last['response']! as String), {
          'id': 'id',
          'rawId': 'raw',
          'response': {
            'clientDataJSON': 'client',
            'authenticatorData': 'auth',
            'signature': 'sig',
          },
          'type': 'public-key',
          'clientExtensionResults': <String, Object?>{},
        });
      },
    );

    test('with no handle sends none', () async {
      final host = signing(first: challenge());
      await Kept(host).backend.passkey(Device());
      expect(host.last.containsKey('handle'), isFalse);
    });

    test('takes no origin from the answer', () async {
      final host = signing(
        first: challenge(
          text: '{"challenge":"AAAA","origin":"https://elsewhere.example"}',
        ),
      );
      final device = Device();
      expect(
        await Kept(host).backend.passkey(device),
        says(const SignInDenied('unreadable')),
      );
      expect(device.requests, isEmpty);
    });

    test('whose options cannot be read asks nobody', () async {
      for (final text in [
        'not JSON',
        '[1]',
        '{"challenge":"a+b"}',
        '{"challenge":"AAAA","extensions":{"appid":"x"}}',
      ]) {
        final device = Device();
        expect(
          await Kept(signing(first: challenge(text: text))).backend
              .passkey(device),
          says(const SignInDenied('unreadable')),
          reason: text,
        );
        expect(device.requests, isEmpty);
      }
    });

    test('the person dismisses is theirs to hear of', () async {
      final device = Device()..before = () => throw const PasskeyCancelled();
      final host = signing();
      await expectLater(
        Kept(host).backend.passkey(device),
        throwsA(isA<PasskeyCancelled>()),
      );
      expect(host.calls, [SignInCall.passkeyChallenge]);
    });

    test('the device fails at is the device\'s failure', () async {
      for (final Object failure in [
        Exception('no key'),
        UnsupportedError('none'),
      ]) {
        final device = Device()..before = () => throw failure;
        await expectLater(
          Kept(signing()).backend.passkey(device),
          throwsA(same(failure)),
        );
      }
    });

    test('for another site is the screen\'s to say', () async {
      const refused = PasskeySiteRefused();
      final device = Device()..before = () => throw refused;
      final host = signing();
      await expectLater(
        Kept(host).backend.passkey(device),
        throwsA(same(refused)),
      );
      expect(host.calls, [SignInCall.passkeyChallenge]);
    });
  });

  group('an answer nobody waits for', () {
    /// Runs [step] with [call]'s reply held back, gives it up with [giveUp], then lets the reply come.
    Future<(Kept, Object?)> late(
      String call,
      Future<Object?> Function(Kept kept) step,
      FutureOr<void> Function(AccessSignIn backend) giveUp,
    ) async {
      final reply = Completer<Object?>();
      final host = answering(call, () => reply.future)
        ..on[SignInCall.startAgain] = () => null;
      final kept = Kept(host);
      Object? outcome;
      final running = step(kept).then(
        (value) => outcome = value,
        onError: (Object error) => outcome = error,
      );
      await pumpEventQueue();
      // Starting again waits for the request to end.
      final given = giveUp(kept.backend);
      reply.complete(done('late'));
      await given;
      await running;
      return (kept, outcome);
    }

    final ways = <String, FutureOr<void> Function(AccessSignIn)>{
      'abandoned': (b) => b.abandon(),
      'started again': (b) => b.startAgain(),
    };

    for (final MapEntry(key: way, value: giveUp) in ways.entries) {
      for (final MapEntry(key: call, value: step) in steps.entries) {
        if (call == SignInCall.passkeyChallenge) continue;
        test('at $call, $way, keeps nothing', () async {
          final (kept, outcome) = await late(
            call,
            (kept) => step(kept.backend, Device()),
            giveUp,
          );
          expect(kept.kept, isEmpty);
          expect(outcome, isNot(isA<SignInDone>()));
        });
      }

      test('at the first question, $way, keeps nothing', () async {
        final (kept, outcome) = await late(
          SignInCall.offer,
          (kept) => kept.backend.offer(),
          giveUp,
        );
        expect(kept.kept, isEmpty);
        expect(outcome, isA<SignInDenied>());
      });

      test('of a challenge, $way, asks nobody', () async {
        final reply = Completer<Object?>();
        final host = answering(SignInCall.passkeyChallenge, () => reply.future)
          ..on[SignInCall.startAgain] = () => null;
        final kept = Kept(host);
        final device = Device();
        final running = kept.backend.passkey(device);
        await pumpEventQueue();
        final given = giveUp(kept.backend);
        reply.complete(challenge());
        await given;
        expect(await running, isNot(isA<SignInDone>()));
        expect(device.requests, isEmpty);
      });

      test('of the device, $way, is not sent', () async {
        final host = answering(SignInCall.passkeyChallenge, challenge)
          ..on[SignInCall.passkey] = done
          ..on[SignInCall.startAgain] = () => null;
        final kept = Kept(host);
        final touched = Completer<void>();
        final device = Device()..before = () => touched.future;
        final running = kept.backend.passkey(device);
        await pumpEventQueue();
        await giveUp(kept.backend);
        touched.complete();
        expect(await running, isNot(isA<SignInDone>()));
        expect(host.calls, isNot(contains(SignInCall.passkey)));
        expect(kept.kept, isEmpty);
      });
    }

    test('does not stop the next one', () async {
      final kept = Kept(answering(SignInCall.proxy, done));
      kept.backend.abandon();
      expect(await kept.backend.proxy(), isA<SignInDone>());
      expect(kept.kept, [null]);
    });
  });

  test('can do every kind unless told', () {
    // No call for a ticket in the binding: an offered one is left out, not a button that does nothing.
    expect(
      Kept(Host()).backend.kinds,
      SignInMethodKind.values.toSet()..remove(SignInMethodKind.negotiate),
    );
    expect(Kept(Host(), kinds: {SignInMethodKind.password}).backend.kinds, {
      SignInMethodKind.password,
    });
  });

  test('no text of it holds a secret', () async {
    final host = answering(
      SignInCall.password,
      () => more(['totp'], next: true, token: 'secret-token'),
    );
    final kept = Kept(host);
    final answer = await kept.backend.password('alice', 'hunter2');
    for (final Object object in [
      kept.backend,
      answer,
      kept.backend.client,
      ...host.requests,
    ]) {
      expect(
        object.toString(),
        isNot(anyOf(contains('hunter2'), contains('secret'))),
      );
    }
  });
}
