// An accepted `done` is the end of the sign-in: while `onDone` runs nothing is offered or tried, and the app is handed no second one.
import 'dart:async';

import 'package:caney/sign_in.dart';
import 'package:caney_access/caney_access.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'host.dart';

/// A sign-in of Alice whose `onDone` is still running.
Future<({Host host, Kept kept, Completer<void> keeping, Future<Object?> alice})>
_keepingAlice() async {
  final host = Host()..on[SignInCall.password] = () => done('alice');
  final kept = Kept(host);
  final keeping = Completer<void>();
  kept.before = () => keeping.future;
  final alice = _settled(kept.backend.password('alice', 'hunter2'));
  await pumpEventQueue();
  host.requests.clear();
  host.on[SignInCall.password] = () => done('bob');
  host.on[SignInCall.offer] = () => more(['password']);
  host.on[SignInCall.startAgain] = () => null;
  return (host: host, kept: kept, keeping: keeping, alice: alice);
}

/// The answer of [call], or what it threw.
Future<Object?> _settled(Future<Object?> call) =>
    call.then<Object?>((answer) => answer, onError: (Object error) => error);

Matcher _says(String text) =>
    isA<Object>().having((a) => a.toString(), 'text', text);

const _ended = 'SignInDenied(ended, ended: true)';

void main() {
  group('while onDone runs', () {
    final calls = <String, Future<Object?> Function(AccessSignIn, Device)>{
      'offer': (b, _) => b.offer(),
      'password': (b, _) => b.password('bob', 'swordfish'),
      'code': (b, _) => b.code('123456', recovery: false),
      'certificate': (b, _) => b.certificate(),
      'accessKey': (b, _) => b.accessKey('the-key'),
      'account': (b, _) => b.account('bob'),
      'proxy': (b, _) => b.proxy(),
      'passkey': (b, device) => b.passkey(device),
      'startAgain': (b, _) => b.startAgain(),
    };

    for (final MapEntry(key: name, value: call) in calls.entries) {
      test(
        '$name sends nothing, and once it kept there is nothing to do',
        () async {
          final run = await _keepingAlice();
          final device = Device();
          var answered = false;
          final bob = _settled(call(run.kept.backend, device));
          unawaited(bob.whenComplete(() => answered = true));
          await pumpEventQueue();
          expect(answered, isFalse);
          expect(run.host.requests, isEmpty);
          run.keeping.complete();
          expect(await run.alice, isA<SignInDone>());
          final answer = await bob;
          if (name == 'offer' || name == 'startAgain') {
            expect(answer, isNull);
          } else {
            expect(answer, _says(_ended));
          }
          expect(run.host.requests, isEmpty);
          expect(device.requests, isEmpty);
          expect(run.kept.kept, ['alice']);
        },
      );
    }

    test('the first question is asked anew when onDone failed', () async {
      final run = await _keepingAlice();
      final offer = run.kept.backend.offer();
      run.keeping.completeError(StateError('no disk'));
      expect((await offer)?.methods, ['password']);
      expect(run.host.calls, ['start_again', 'offer']);
      expect(run.kept.kept, isEmpty);
    });

    test('a step is sent when onDone failed', () async {
      final run = await _keepingAlice();
      run.kept.before = null;
      final bob = run.kept.backend.password('bob', 'swordfish');
      run.keeping.completeError(StateError('no disk'));
      expect(await run.alice, isA<StateError>());
      expect(await bob, isA<SignInDone>());
      expect(run.host.calls, ['start_again', 'password']);
      expect(run.kept.kept, ['bob']);
    });
  });

  group('the flow, when the step\'s time runs out while onDone runs', () {
    Future<
      ({Host host, Kept kept, Completer<void> keeping, List<String> signedIn})
    >
    atDone(WidgetTester tester) async {
      tester.view.physicalSize = const Size(800, 900);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      final host = Host();
      final kept = Kept(host);
      final keeping = Completer<void>();
      kept.before = () => keeping.future;
      host.on[SignInCall.offer] = () => more(['totp'], next: true, endsInS: 10);
      host.on[SignInCall.code] = () => done('alice');
      host.on[SignInCall.startAgain] = () => null;
      final signedIn = <String>[];
      await tester.pumpWidget(
        MaterialApp(
          home: SignInFlow(
            backend: kept.backend,
            brand: const SignInBrand(name: 'Acme'),
            onSignedIn: () => signedIn.add('${kept.kept}'),
          ),
        ),
      );
      await tester.pump();
      await tester.pump();
      await tester.pump(const Duration(seconds: 9));
      await tester.enterText(
        find.byKey(const ValueKey('sign-in-secret-totp')),
        '123456',
      );
      await tester.pump();
      await tester.tap(find.byKey(const ValueKey('sign-in-submit')));
      await tester.pump();
      await tester.pump(const Duration(seconds: 2));
      await tester.pump();
      return (host: host, kept: kept, keeping: keeping, signedIn: signedIn);
    }

    testWidgets('it is busy, offers nothing and then is signed in', (
      tester,
    ) async {
      final run = await atDone(tester);
      expect(run.host.calls, ['offer', 'code']);
      expect(find.byKey(const ValueKey('flow-loading')), findsOneWidget);
      run.keeping.complete();
      await tester.pump();
      await tester.pump();
      await tester.pump();
      expect(run.signedIn, ['[alice]']);
      expect(run.host.calls, ['offer', 'code']);
      expect(find.textContaining('ran out'), findsNothing);
    });

    testWidgets('and begins again once onDone failed', (tester) async {
      final run = await atDone(tester);
      run.keeping.completeError(StateError('no disk'));
      await tester.pump();
      await tester.pump();
      await tester.pump();
      expect(run.signedIn, isEmpty);
      expect(run.host.calls, ['offer', 'code', 'start_again', 'offer']);
      expect(find.textContaining('ran out'), findsOneWidget);
    });
  });
}
