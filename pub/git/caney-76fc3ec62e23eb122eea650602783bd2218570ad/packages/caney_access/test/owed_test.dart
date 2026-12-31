// An end the host is owed: nothing is asked until it got through, and a sign-in that was kept is left alone.
import 'dart:async';

import 'package:caney/sign_in.dart';
import 'package:caney_access/caney_access.dart';
import 'package:flutter_test/flutter_test.dart';

import 'host.dart';

({AccessSignIn backend, List<Object?> kept, List<bool> keeps}) _over(
  CookieHost host,
) {
  final kept = <Object?>[];
  // What the next `onDone`s do: false throws. Those not listed keep.
  final keeps = <bool>[];
  return (
    backend: AccessSignIn(
      address: address,
      send: host.send,
      onDone: (data) {
        if (keeps.isNotEmpty && !keeps.removeAt(0)) throw StateError('disk');
        kept.add(data);
      },
    ),
    kept: kept,
    keeps: keeps,
  );
}

Future<Object?> _settled(Future<Object?> call) =>
    call.then<Object?>((answer) => answer, onError: (Object error) => error);

/// A password of [name] that the host answers `done`.
Future<Object?> _signIn(
  CookieHost host,
  AccessSignIn backend,
  String name,
) async {
  final answer = _settled(backend.password(name, 'x'));
  await pumpEventQueue();
  host.answers[name]!.complete();
  return answer;
}

/// Alice's password given up, her cookie there all the same, and the end not getting through.
Future<
  ({
    CookieHost host,
    ({AccessSignIn backend, List<Object?> kept, List<bool> keeps}) run,
  })
>
_owing() async {
  final host = CookieHost()..startAgainFails = true;
  final run = _over(host);
  unawaited(_settled(run.backend.password('alice', 'x')));
  await pumpEventQueue();
  run.backend.abandon();
  host.answers['alice']!.complete();
  await pumpEventQueue();
  return (host: host, run: run);
}

void main() {
  test(
    'a done that onDone does not keep is ended before anything is asked',
    () async {
      final host = CookieHost();
      final run = _over(host);
      run.keeps.add(false);
      expect(await _signIn(host, run.backend, 'alice'), isA<StateError>());
      await pumpEventQueue();
      expect(host.calls, ['password', 'start_again']);
      expect(host.cookie, isNull);
      expect((await run.backend.offer())?.methods, ['password']);
      expect(run.kept, isEmpty);
    },
  );

  // Another flow may take the backend between the reply and the step that waited for it.
  test('a done given up as it arrives is kept or ended', () async {
    for (var hops = 0; hops < 30; hops++) {
      final reply = Completer<Object?>();
      final host = Host()
        ..on[SignInCall.password] = () {
          return reply.future;
        }
        ..on[SignInCall.startAgain] = () {
          return null;
        };
      final kept = Kept(host);
      final step = kept.backend.password('alice', 'x');
      await pumpEventQueue();
      var left = hops;
      void later() =>
          left-- == 0 ? kept.backend.abandon() : scheduleMicrotask(later);
      scheduleMicrotask(later);
      reply.complete(done('session'));
      await step;
      await pumpEventQueue();
      expect(
        kept.kept.isNotEmpty || host.calls.contains(SignInCall.startAgain),
        isTrue,
        reason: 'abandoned after $hops microtasks: ${host.calls}',
      );
    }
  });

  test('an end that does not get through is owed until one does', () async {
    final (:host, :run) = await _owing();
    expect(host.cookie, 'alice');
    for (var i = 0; i < 2; i++) {
      // The host is not reached: that is what the person is told, and nobody is signed in.
      await expectLater(run.backend.offer(), throwsStateError);
      expect(
        await run.backend.password('bob', 'x'),
        isA<SignInDenied>().having((a) => a.reason, 'reason', 'unreachable'),
      );
    }
    expect(host.calls, isNot(contains('offer')));
    expect(host.calls.where((call) => call == 'password'), hasLength(1));
    host.startAgainFails = false;
    expect((await run.backend.offer())?.methods, ['password']);
    expect(host.calls.last, 'offer');
    expect(host.cookie, isNull);
    expect(run.kept, isEmpty);
  });

  test('an end the host refuses is owed until one gets through', () async {
    final host = CookieHost()..startAgainReply = refused('unavailable');
    final run = _over(host);
    unawaited(_settled(run.backend.password('alice', 'x')));
    await pumpEventQueue();
    run.backend.abandon();
    host.answers['alice']!.complete();
    await pumpEventQueue();
    // Her cookie is there, and the host has not ended it: nobody is signed in by it.
    expect(host.cookie, 'alice');
    final notReached = throwsA(isNot(isA<SignInDenied>()));
    await expectLater(run.backend.offer(), notReached);
    expect(
      await run.backend.password('bob', 'x'),
      isA<SignInDenied>().having((a) => a.reason, 'reason', 'unreachable'),
    );
    await expectLater(run.backend.startAgain(), notReached);
    expect(host.calls, isNot(contains('offer')));
    expect(run.kept, isEmpty);
    host.startAgainReply = null;
    expect((await run.backend.offer())?.methods, ['password']);
    expect(host.cookie, isNull);
    expect(run.kept, isEmpty);
  });

  // Its cookie came with the head of a reply whose body was lost, or was no reply of the host's.
  for (final (name, reply) in [
    ('no reply', () => throw StateError('reset')),
    ('a reply that cannot be read', () => {'kind': 'other'}),
  ]) {
    test('a step with $name signs nobody else in as its person', () async {
      final host = CookieHost();
      final kept = <Object?>[];
      final backend = AccessSignIn(
        address: address,
        send: (request, givenUp) async {
          if (request.call != SignInCall.password) {
            return host.send(request, givenUp);
          }
          host.requests.add(request);
          host.cookie = request.body['name']! as String;
          return reply();
        },
        onDone: kept.add,
      );
      expect(await backend.password('alice', 'x'), isA<SignInDenied>());
      // She may try the same step again.
      expect(await backend.password('alice', 'x'), isA<SignInDenied>());
      expect(host.calls, ['password', 'password']);
      expect((await backend.offer())?.methods, ['password']);
      expect(host.calls, ['password', 'password', 'start_again', 'offer']);
      expect(kept, isEmpty);
    });
  }

  test('startAgain ends no sign-in that was kept', () async {
    final host = CookieHost();
    final run = _over(host);
    expect(await _signIn(host, run.backend, 'alice'), isA<SignInDone>());
    await run.backend.startAgain();
    expect(host.calls, ['password']);
    expect(host.cookie, 'alice');
    // Signed out, as the host's next answer says.
    host.cookie = null;
    await run.backend.offer();
    await run.backend.startAgain();
    expect(host.calls, ['password', 'offer', 'start_again']);
  });

  // A host too busy to answer has not said that nobody is signed in.
  test('a refused first question leaves a kept sign-in alone', () async {
    final host = CookieHost();
    final run = _over(host);
    expect(await _signIn(host, run.backend, 'alice'), isA<SignInDone>());
    host.offerReply = refused('unavailable');
    await expectLater(run.backend.offer(), throwsA(isA<SignInDenied>()));
    await run.backend.startAgain();
    expect(host.calls, ['password', 'offer']);
    expect(host.cookie, 'alice');
  });

  test('a request of the app\'s own holds no end back', () async {
    final host = CookieHost();
    final run = _over(host);
    unawaited(run.backend.client.password('poll', 'x'));
    unawaited(_settled(run.backend.password('alice', 'x')));
    await pumpEventQueue();
    run.backend.abandon();
    host.answers['alice']!.complete();
    await pumpEventQueue();
    expect(host.calls, ['password', 'password', 'start_again']);
  });
}
