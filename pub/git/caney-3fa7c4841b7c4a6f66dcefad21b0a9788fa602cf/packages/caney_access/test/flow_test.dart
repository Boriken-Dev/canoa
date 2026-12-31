// The whole SignInFlow over AccessSignIn and a stand-in host.
import 'dart:async';

import 'package:caney/sign_in.dart';
import 'package:caney_access/caney_access.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'host.dart';

Finder _account() => find.byKey(const ValueKey('sign-in-account'));
Finder _secret(SignInMethodKind kind) =>
    find.byKey(ValueKey('sign-in-secret-${kind.id}'));
Finder _submit() => find.byKey(const ValueKey('sign-in-submit'));

/// A host, what was kept, and the flow over them.
class _Run {
  final host = Host();
  late final kept = Kept(host)..before = () => keeping?.call();
  final device = Device();
  FutureOr<void> Function()? keeping;

  /// What happened, in order: `kept` and `signed in`.
  final events = <String>[];

  Widget app({AccessSignIn? backend}) => MaterialApp(
    home: SignInFlow(
      backend: backend ?? kept.backend,
      brand: const SignInBrand(name: 'Acme'),
      passkeys: device,
      onSignedIn: () => events.add('signed in after ${kept.kept.length} kept'),
    ),
  );

  Future<void> show(WidgetTester tester) async {
    tester.view.physicalSize = const Size(800, 900);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(app());
    await _settle(tester);
  }
}

Future<void> _settle(WidgetTester tester) async {
  for (var i = 0; i < 5; i++) {
    await tester.pump();
  }
}

Future<void> _enter(WidgetTester tester, Finder field, String text) async {
  await tester.enterText(field, text);
  await tester.pump();
}

Future<void> _press(WidgetTester tester) async {
  await tester.tap(_submit());
  await _settle(tester);
}

Future<void> _password(WidgetTester tester) async {
  await _enter(tester, _account(), 'alice');
  await _enter(tester, _secret(SignInMethodKind.password), 'hunter2');
  await _press(tester);
}

Future<void> _code(WidgetTester tester) async {
  await _enter(tester, _secret(SignInMethodKind.totp), '123456');
  await _press(tester);
}

/// A run at a code step, `waiting` the token.
Future<_Run> _atCode(WidgetTester tester, {int? endsInS}) async {
  final run = _Run();
  run.host.on[SignInCall.offer] = () => more(['password']);
  run.host.on[SignInCall.password] = () =>
      more(['totp'], next: true, endsInS: endsInS, token: 'waiting');
  await run.show(tester);
  await _password(tester);
  return run;
}

/// A run whose first screen is a passkey's button.
Future<_Run> _atPasskey(WidgetTester tester) async {
  final run = _Run();
  run.host.on[SignInCall.offer] = () => more(['passkey']);
  run.host.on[SignInCall.passkeyChallenge] = challenge;
  run.host.on[SignInCall.passkey] = () => done('session');
  await run.show(tester);
  return run;
}

void main() {
  testWidgets('a password, then a code: kept, then signed in', (tester) async {
    final run = await _atCode(tester);
    run.host.on[SignInCall.code] = () => done('session');
    await _code(tester);
    expect(run.host.last, {'code': '123456', 'token': 'waiting'});
    expect(run.kept.kept, ['session']);
    expect(run.events, ['signed in after 1 kept']);
  });

  testWidgets('signed in already is kept, then signed in', (tester) async {
    final run = _Run();
    run.host.on[SignInCall.offer] = () => done('session');
    await run.show(tester);
    expect(run.events, ['signed in after 1 kept']);
  });

  testWidgets('a method nobody knows is left out', (tester) async {
    final run = _Run();
    run.host.on[SignInCall.offer] = () => more(['retina_scan', 'password']);
    await run.show(tester);
    expect(_secret(SignInMethodKind.password), findsOneWidget);
    expect(find.text('retina_scan'), findsNothing);
  });

  testWidgets('a refusal is said, and a wait counted', (tester) async {
    final run = await _atCode(tester);
    run.host.on[SignInCall.code] = () => refused('failed');
    await _code(tester);
    expect(find.text('That code was not accepted.'), findsOneWidget);
    run.host.on[SignInCall.code] = () => refused('unavailable', againInS: 30);
    await _code(tester);
    expect(find.textContaining('Try again in 30 seconds.'), findsOneWidget);
    expect(find.textContaining('not available right now'), findsOneWidget);
    await tester.pump(const Duration(seconds: 31));
  });

  testWidgets('a step the app refuses ends the wait, and says why', (
    tester,
  ) async {
    final run = await _atCode(tester);
    run.host.on[SignInCall.code] = () =>
        throw const SignInDenied('unavailable');
    run.host.on[SignInCall.startAgain] = () => null;
    await _code(tester);
    expect(run.host.calls.skip(2), [
      SignInCall.code,
      SignInCall.startAgain,
      SignInCall.offer,
    ]);
    expect(_secret(SignInMethodKind.password), findsOneWidget);
    expect(find.textContaining('not available right now'), findsOneWidget);
  });

  testWidgets(
    'a sign-in the host ended starts again with its reason and its count',
    (tester) async {
      final run = await _atCode(tester);
      run.host.on[SignInCall.code] = () =>
          refused('too_many_attempts', ended: true, againInS: 60);
      await _code(tester);
      expect(run.host.calls.last, SignInCall.offer);
      expect(run.host.last, isEmpty);
      expect(_secret(SignInMethodKind.password), findsOneWidget);
      expect(
        find.text('Too many attempts. Try again in 60 seconds.'),
        findsOneWidget,
      );
      await tester.pump(const Duration(seconds: 61));
    },
  );

  testWidgets(
    'no reply, or an unreadable one, keeps the step to be tried again',
    (tester) async {
      final run = await _atCode(tester);
      for (final (reply, said) in <(Object? Function(), String)>[
        (() => throw TimeoutException('slow'), 'Cannot reach the server.'),
        (() => throw StateError('closed'), 'Cannot reach the server.'),
        (() => {'kind': 'perhaps'}, 'The server\'s answer could not be read.'),
      ]) {
        run.host.on[SignInCall.code] = reply;
        await _code(tester);
        expect(find.text(said), findsOneWidget);
        expect(_secret(SignInMethodKind.totp), findsOneWidget);
      }
      run.host.on[SignInCall.code] = done;
      await _code(tester);
      expect(run.host.last['token'], 'waiting');
      expect(run.events, ['signed in after 1 kept']);
    },
  );

  testWidgets('an unreadable first reply is said, and asked again', (
    tester,
  ) async {
    final run = _Run();
    run.host.on[SignInCall.offer] = () => {'kind': 'perhaps'};
    await run.show(tester);
    expect(
      find.text('The server\'s answer could not be read.'),
      findsOneWidget,
    );
    run.host.on[SignInCall.offer] = () => more(['password']);
    await tester.tap(find.byKey(const ValueKey('sign-in-retry')));
    await _settle(tester);
    expect(_secret(SignInMethodKind.password), findsOneWidget);
  });

  testWidgets(
    'a session that cannot be kept reads as failed, and signs nobody in',
    (tester) async {
      final run = await _atCode(tester);
      run.keeping = () => throw Exception('disk full');
      run.host.on[SignInCall.code] = () => done('session');
      await _code(tester);
      expect(find.text('Sign in failed. Try again.'), findsOneWidget);
      expect(run.events, isEmpty);
    },
  );

  testWidgets('the same at the first question, with a retry', (tester) async {
    final run = _Run();
    run.keeping = () => throw Exception('disk full');
    run.host.on[SignInCall.offer] = () => done('session');
    await run.show(tester);
    expect(find.text('Sign in failed. Try again.'), findsOneWidget);
    expect(run.events, isEmpty);
    run.keeping = null;
    await tester.tap(find.byKey(const ValueKey('sign-in-retry')));
    await _settle(tester);
    expect(run.events, ['signed in after 1 kept']);
  });

  group('a passkey', () {
    testWidgets('is signed by the app\'s own authenticator', (tester) async {
      final run = await _atPasskey(tester);
      await _press(tester);
      expect(run.device.requests.single.origin, 'https://host.example:8443');
      expect(run.kept.kept, ['session']);
      expect(run.events, ['signed in after 1 kept']);
    });

    testWidgets('dismissed, failed, or for another site says which', (
      tester,
    ) async {
      final run = await _atPasskey(tester);
      for (final (Object thrown, said) in [
        (const PasskeyCancelled(), 'The passkey was not used.'),
        (Exception('no key'), 'Sign in failed. Try again.'),
        (const PasskeySiteRefused(), const SignInStrings().passkeySite),
      ]) {
        run.device.before = () => throw thrown;
        await _press(tester);
        expect(find.text(said), findsOneWidget);
      }
      expect(run.host.calls, isNot(contains(SignInCall.passkey)));
    });

    testWidgets('with no reply reads as a server not reached', (tester) async {
      final run = await _atPasskey(tester);
      run.host.on[SignInCall.passkeyChallenge] = () =>
          throw TimeoutException('slow');
      await _press(tester);
      expect(find.text('Cannot reach the server.'), findsOneWidget);
      expect(run.device.requests, isEmpty);
    });

    testWidgets('followed by a password names no account', (tester) async {
      final run = await _atPasskey(tester);
      run.host.on[SignInCall.passkey] = () =>
          more(['password'], next: true, token: 'waiting');
      await _press(tester);
      expect(_account(), findsNothing);
      run.host.on[SignInCall.password] = done;
      await _enter(tester, _secret(SignInMethodKind.password), 'hunter2');
      await _press(tester);
      expect(run.host.last, {'password': 'hunter2', 'token': 'waiting'});
      expect(run.events, ['signed in after 1 kept']);
    });
  });

  group('a late done keeps nothing', () {
    Future<(_Run, Completer<Object?>)> waiting(
      WidgetTester tester, {
      int? endsInS,
    }) async {
      final run = await _atCode(tester, endsInS: endsInS);
      final reply = Completer<Object?>();
      run.host.on[SignInCall.code] = () => reply.future;
      run.host.on[SignInCall.startAgain] = () => null;
      await _enter(tester, _secret(SignInMethodKind.totp), '123456');
      await tester.tap(_submit());
      await tester.pump();
      return (run, reply);
    }

    Future<void> arrives(
      WidgetTester tester,
      _Run run,
      Completer<Object?> reply,
    ) async {
      reply.complete(done('late'));
      await _settle(tester);
      expect(run.kept.kept, isEmpty);
      expect(run.events, isEmpty);
    }

    testWidgets('after the time is up', (tester) async {
      final (run, reply) = await waiting(tester, endsInS: 10);
      await tester.pump(const Duration(seconds: 11));
      await _settle(tester);
      await arrives(tester, run, reply);
      expect(_secret(SignInMethodKind.password), findsOneWidget);
    });

    testWidgets('after another backend', (tester) async {
      final (run, reply) = await waiting(tester);
      final other = Host()..on[SignInCall.offer] = () => more(['password']);
      await tester.pumpWidget(run.app(backend: Kept(other).backend));
      await _settle(tester);
      await arrives(tester, run, reply);
    });

    testWidgets('after the flow is gone', (tester) async {
      final (run, reply) = await waiting(tester);
      await tester.pumpWidget(const SizedBox());
      await arrives(tester, run, reply);
    });

    testWidgets('of the first question of a flow that is gone', (tester) async {
      final run = _Run();
      final reply = Completer<Object?>();
      run.host.on[SignInCall.offer] = () => reply.future;
      await run.show(tester);
      await tester.pumpWidget(const SizedBox());
      await arrives(tester, run, reply);
    });
  });

  testWidgets('a flow that moves in the tree still keeps its first answer', (
    tester,
  ) async {
    final run = _Run();
    final replies = <Completer<Object?>>[];
    run.host.on[SignInCall.offer] = () {
      replies.add(Completer<Object?>());
      return replies.last.future;
    };
    await run.show(tester);
    await tester.pumpWidget(
      KeyedSubtree(key: const ValueKey('moved'), child: run.app()),
    );
    await _settle(tester);
    expect(replies, hasLength(2));
    replies.last.complete(done('session'));
    await _settle(tester);
    // What the flow that left had asked is answered too, and is nothing.
    replies.first.complete(more(['password']));
    await _settle(tester);
    expect(run.kept.kept, ['session']);
    expect(run.events, ['signed in after 1 kept']);
  });
}
