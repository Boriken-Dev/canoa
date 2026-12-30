// A request that never ends, or ends late: the time limit ends the wait, and what arrives after it is ended at the host.
import 'dart:async';

import 'package:caney/sign_in.dart';
import 'package:caney_access/caney_access.dart';
import 'package:flutter_test/flutter_test.dart';

import 'host.dart';

const _limit = Duration(milliseconds: 30);

AccessSignIn _over(Host host) => AccessSignIn(
  address: address,
  send: host.send,
  onDone: (_) {},
  timeLimit: _limit,
);

Future<Object?> _settled(Future<Object?> call) =>
    call.then<Object?>((answer) => answer, onError: (Object error) => error);

Matcher _denied(String reason) =>
    isA<SignInDenied>().having((a) => a.reason, 'reason', reason);

void main() {
  test(
    'a first question that is never answered throws, and is told so',
    () async {
      var told = false;
      final backend = AccessSignIn(
        address: address,
        send: (request, givenUp) {
          unawaited(givenUp.then((_) => told = true));
          return Completer<Object?>().future;
        },
        onDone: (_) {},
        timeLimit: _limit,
      );
      await expectLater(backend.offer(), throwsA(isA<TimeoutException>()));
      await pumpEventQueue();
      expect(told, isTrue);
    },
  );

  test(
    'a step given up and never answered holds the next question only so long',
    () async {
      final host = Host()
        ..on[SignInCall.password] = () {
          return Completer<Object?>().future;
        }
        ..on[SignInCall.startAgain] = () {
          return null;
        }
        ..on[SignInCall.offer] = () => more(['password']);
      final backend = _over(host);
      unawaited(_settled(backend.password('alice', 'x')));
      await pumpEventQueue();
      backend.abandon();
      expect((await backend.offer())?.methods, ['password']);
      expect(host.calls, ['password', 'start_again', 'offer']);
    },
  );

  test('a start_again that is never answered is not waited for ever', () async {
    final host = Host()
      ..on[SignInCall.password] = () {
        return Completer<Object?>().future;
      }
      ..on[SignInCall.startAgain] = () {
        return Completer<Object?>().future;
      };
    final backend = _over(host);
    expect(await backend.password('alice', 'x'), _denied('unreachable'));
    await expectLater(backend.offer(), throwsA(isA<TimeoutException>()));
    expect(host.calls, isNot(contains('offer')));
  });

  // A browser asks which certificate, and for its PIN, while the request is out.
  testWidgets('a certificate is waited for as long as a person takes', (
    tester,
  ) async {
    final host = Host()
      ..on[SignInCall.certificate] = () {
        return Future.delayed(const Duration(minutes: 4), done);
      };
    final kept = Kept(host);
    final step = kept.backend.certificate();
    await tester.pump(const Duration(minutes: 4));
    expect(await step, isA<SignInDone>());
    expect(host.calls, ['certificate']);

    host
      ..on[SignInCall.certificate] = () {
        return Completer<Object?>().future;
      }
      ..on[SignInCall.startAgain] = () {
        return null;
      };
    final never = kept.backend.certificate();
    await tester.pump(const Duration(minutes: 5));
    expect(await never, _denied('unreachable'));
  });

  test('a done that comes after the limit is ended as it comes', () async {
    final late_ = Completer<Object?>();
    final host = Host()
      ..on[SignInCall.password] = () {
        return late_.future;
      }
      ..on[SignInCall.startAgain] = () {
        return null;
      };
    final backend = _over(host);
    expect(await backend.password('alice', 'x'), _denied('unreachable'));
    await pumpEventQueue();
    expect(host.calls, ['password', 'start_again']);
    late_.complete(done('alice'));
    await pumpEventQueue();
    expect(host.calls, ['password', 'start_again', 'start_again']);
  });
}
