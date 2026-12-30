// A call that is given up: its request is aborted, and a cookie it may still set is cleared before anybody else is asked.
import 'dart:async';

import 'package:caney/sign_in.dart';
import 'package:caney_access/caney_access.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'host.dart';

({AccessSignIn backend, List<Object?> kept}) _over(CookieHost host) {
  final kept = <Object?>[];
  return (
    backend: AccessSignIn(address: address, send: host.send, onDone: kept.add),
    kept: kept,
  );
}

/// [call], with what it threw as its answer.
Future<Object?> _settled(Future<Object?> call) =>
    call.then<Object?>((answer) => answer, onError: (Object error) => error);

void main() {
  final ways = <String, void Function(AccessSignIn)>{
    'abandoned': (b) => b.abandon(),
    'started again': (b) => unawaited(b.startAgain()),
    'abandoned and started again': (b) {
      b.abandon();
      unawaited(b.startAgain());
    },
  };

  for (final MapEntry(key: way, value: give) in ways.entries) {
    group(way, () {
      test('the request is told', () async {
        final host = CookieHost();
        final run = _over(host);
        unawaited(_settled(run.backend.password('alice', 'hunter2')));
        await pumpEventQueue();
        expect(host.given[SignInCall.password], isFalse);
        give(run.backend);
        await pumpEventQueue();
        expect(host.given[SignInCall.password], isTrue);
      });

      test('an app that aborts: the host is told at once', () async {
        final host = CookieHost(aborts: true);
        final run = _over(host);
        unawaited(_settled(run.backend.password('alice', 'hunter2')));
        await pumpEventQueue();
        give(run.backend);
        final offer = await run.backend.offer();
        expect(offer?.methods, ['password']);
        expect(host.calls, ['password', 'start_again', 'offer']);
        expect(host.cookie, isNull);
        expect(run.kept, isEmpty);
      });

      test('an app that does not abort: a late cookie is cleared '
          'before anybody is asked', () async {
        final host = CookieHost();
        final run = _over(host);
        unawaited(_settled(run.backend.password('alice', 'hunter2')));
        await pumpEventQueue();
        give(run.backend);
        final offer = _settled(run.backend.offer());
        await pumpEventQueue();
        // Neither the question nor the end goes out while the old request can still set its cookie.
        expect(host.calls, ['password']);
        host.answers['alice']!.complete();
        expect(await offer, isA<SignInOffer>());
        expect(host.calls, ['password', 'start_again', 'offer']);
        expect(host.cookie, isNull);
        expect(run.kept, isEmpty);
      });
    });
  }

  test('a request of the app\'s own is never given up', () async {
    final host = CookieHost();
    final run = _over(host);
    unawaited(run.backend.client.password('alice', 'hunter2'));
    await pumpEventQueue();
    run.backend.abandon();
    await pumpEventQueue();
    expect(host.given[SignInCall.password], isFalse);
    expect(host.calls, ['password']);
  });

  test('nothing is ended when nothing that signs in was out', () async {
    final host = CookieHost();
    final run = _over(host);
    await run.backend.code('123456', recovery: false);
    run.backend.abandon();
    final offered = run.backend.offer();
    await pumpEventQueue();
    run.backend.abandon();
    await _settled(offered);
    await pumpEventQueue();
    expect(host.calls, ['code', 'offer']);
  });

  test('startAgain throws what its own request threw', () async {
    final host = CookieHost(aborts: true)..startAgainFails = true;
    final run = _over(host);
    unawaited(_settled(run.backend.password('alice', 'hunter2')));
    await pumpEventQueue();
    final told = <String>[];
    final print = debugPrint;
    debugPrint = (message, {wrapWidth}) => told.add(message!);
    addTearDown(() => debugPrint = print);
    await expectLater(run.backend.startAgain(), throwsStateError);
    expect(told, contains('AccessSignIn: start_again: no reply (StateError)'));
    host.startAgainFails = false;
    expect((await run.backend.offer())?.methods, ['password']);
  });

  testWidgets('a flow whose time runs out asks again only once the request '
      'has ended and the host was told', (tester) async {
    tester.view.physicalSize = const Size(800, 900);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final host = Host();
    final kept = Kept(host);
    final code = Completer<Object?>();
    host.on[SignInCall.offer] = () => more(['totp'], next: true, endsInS: 10);
    host.on[SignInCall.code] = () => code.future;
    host.on[SignInCall.startAgain] = () => null;
    var signedIn = 0;
    await tester.pumpWidget(
      MaterialApp(
        home: SignInFlow(
          backend: kept.backend,
          brand: const SignInBrand(name: 'Acme'),
          onSignedIn: () => signedIn++,
        ),
      ),
    );
    await tester.pump();
    await tester.pump();
    await tester.enterText(
      find.byKey(const ValueKey('sign-in-secret-totp')),
      '123456',
    );
    await tester.pump();
    await tester.tap(find.byKey(const ValueKey('sign-in-submit')));
    await tester.pump();
    await tester.pump(const Duration(seconds: 11));
    await tester.pump();
    expect(host.calls, ['offer', 'code']);
    code.complete(done('alice'));
    await tester.pump();
    await tester.pump();
    await tester.pump();
    expect(host.calls, ['offer', 'code', 'start_again', 'offer']);
    expect(signedIn, 0);
    expect(kept.kept, isEmpty);
  });

  group('a late reply changes no token', () {
    final ways = <String, void Function(AccessSignIn)>{
      'abandoned': (b) => b.abandon(),
      'started again': (b) => unawaited(b.startAgain()),
    };

    for (final MapEntry(key: way, value: give) in ways.entries) {
      for (final (late_, what) in [
        (more(['totp'], next: true, token: 'late'), 'more'),
        (done(), 'done'),
        (refused('failed', ended: true), 'end'),
      ]) {
        test('a late $what, $way', () async {
          final host = Host();
          final kept = Kept(host);
          host.on[SignInCall.password] = () =>
              more(['totp'], next: true, token: 'waiting');
          await kept.backend.password('alice', 'hunter2');
          final answer = Completer<Object?>();
          host.on[SignInCall.code] = () => answer.future;
          host.on[SignInCall.startAgain] = () => null;
          final given = kept.backend.code('123456', recovery: false);
          await pumpEventQueue();
          give(kept.backend);
          host.on[SignInCall.password] = () =>
              more(['totp'], next: true, token: 'newer');
          final next = kept.backend.password('bob', 'swordfish');
          await pumpEventQueue();
          expect(host.calls, ['password', 'code']);
          answer.complete(late_);
          await given;
          await next;
          expect(host.calls, ['password', 'code', 'start_again', 'password']);
          expect(host.requests[2].body, {'token': 'waiting'});
          expect(host.last, {'name': 'bob', 'password': 'swordfish'});
          host.on[SignInCall.recoveryCode] = () => refused('failed');
          await kept.backend.code('abcd', recovery: true);
          expect(host.last['token'], 'newer');
        });
      }
    }
  });
}
