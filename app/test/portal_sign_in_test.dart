// The sign-in a portal's page shows before the app: caney's `SignInFlow` over the portal's own form, reading status codes,
// `Retry-After` and `Portal-Refusal`. The portal is a stand-in HTTP client that answers the way `docs/portal.md` says.
@TestOn('vm')
library;

import 'dart:convert';

import 'package:caney/sign_in.dart' show PasskeyAssertion, PasskeyAuthenticator, PasskeyRequest, PasskeySiteRefused, SignInMethodKind, SignInStrings;
import 'package:canoa/l10n/app_text.dart';
import 'package:canoa/served/app_base.dart';
import 'package:canoa/served/portal_sign_in.dart';
import 'package:canoa/served/portal_sign_in_backend.dart';
import 'package:canoa/served/portal_sign_in_page.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';

final _base = Uri.parse('http://localhost:7890/');

/// A portal that knows whether a session holds, what it offers and what a post to `/portal/login` answers.
final class _Portal {
  _Portal({this.methods = const ['password'], this.next = false, this.rpId = 'localhost'});

  /// The relying party the portal names in a passkey challenge; null leaves it out.
  final String? rpId;

  List<String> methods;
  bool next;
  bool session = false;
  int methodsStatus = 200;
  String? methodsRefusal;
  String? setup;

  /// What the offer of a waiting sign-in adds (`ends_in_s`, `setup`, `certificate`) in the body.
  int? endsIn;
  bool? certificate;

  /// Requests that fail the way a connection that does not answer does, by `METHOD /path`.
  final unreachable = <String>{};

  /// What the next posts to `/portal/login` answer, one each; the last repeats.
  final answers = <http.Response Function(Map<String, String> form)>[];
  final posted = <Map<String, String>>[];
  final asked = <String>[];

  MockClient get client => MockClient((request) async {
    asked.add('${request.method} ${request.url.path}');
    if (unreachable.contains('${request.method} ${request.url.path}')) throw http.ClientException('connection refused');
    switch ((request.method, request.url.path)) {
      case ('GET', '/portal/session'):
        return http.Response('{}', session ? 200 : 401);
      case ('GET', '/portal/methods'):
        if (methodsStatus != 200) {
          return http.Response('', methodsStatus, headers: {'portal-refusal': ?methodsRefusal});
        }
        return http.Response(
          jsonEncode({
            'methods': methods,
            'next': next,
            if (next) 'ends_in_s': ?endsIn,
            if (next) 'setup': ?setup,
            'certificate': ?certificate,
          }),
          200,
        );
      case ('POST', '/portal/passkey'):
        return http.Response(
          jsonEncode({
            'options': {
              'publicKey': {
                'challenge': 'Y2hhbGxlbmdl',
                'rpId': ?rpId,
                'allowCredentials': [
                  {'id': 'AQID', 'type': 'public-key'},
                ],
                'userVerification': 'preferred',
                'timeout': 60000,
              },
            },
          }),
          200,
        );
      case ('POST', '/portal/login'):
        final form = request.bodyFields;
        posted.add(form);
        final answer = answers.length > 1 ? answers.removeAt(0) : answers.first;
        return answer(form);
      default:
        return http.Response('', 404);
    }
  });
}

http.Response _refused(int status, String reason, {Map<String, String> more = const {}}) =>
    http.Response('', status, headers: {'portal-refusal': reason, ...more});

Future<({List<int> signedIn, List<String> handoff})> _pump(WidgetTester tester, _Portal portal, {PasskeyAuthenticator? passkeys, void Function(Uri)? openPage, Size size = const Size(800, 900), bool settle = true}) async {
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  final signedIn = <int>[];
  final handoff = <String>[];
  await tester.pumpWidget(
    PortalSignInApp(
      client: PortalSignInClient(base: _base, client: portal.client),
      onSignedIn: () => signedIn.add(1),
      onHandoff: handoff.add,
      passkeys: passkeys,
      openPage: openPage,
    ),
  );
  if (settle) {
    await tester.pumpAndSettle();
  } else {
    await tester.pump(const Duration(milliseconds: 50));
  }
  return (signedIn: signedIn, handoff: handoff);
}

Finder get _account => find.byKey(const ValueKey('sign-in-account'));
Finder _secret(String id) => find.byKey(ValueKey('sign-in-secret-$id'));
Finder get _submit => find.byKey(const ValueKey('sign-in-submit'));

Future<void> _enter(WidgetTester tester, Finder field, String text) async {
  await tester.enterText(field, text);
  await tester.pump();
}

Future<void> _signInWithPassword(WidgetTester tester) async {
  await _enter(tester, _account, 'canoatesta');
  await _enter(tester, _secret('password'), 'pw');
  await tester.tap(_submit);
  await tester.pumpAndSettle();
}

String _text(String key, [Map<String, Object?> args = const {}]) => AppText.english(key, args);

void main() {
  testWidgets('a session that holds goes straight in, with no screen', (tester) async {
    final portal = _Portal()..session = true;
    final result = await _pump(tester, portal, settle: false);
    expect(result.signedIn, [1]);
    expect(portal.asked, ['GET /portal/session']);
  });

  testWidgets('the ways in are the portal\'s, the form is the old page\'s, and a redirect ending in a session is signed in', (tester) async {
    final portal = _Portal(methods: ['password', 'certificate']);
    portal.answers.add((form) {
      portal.session = true;
      return http.Response('', 200);
    });
    final result = await _pump(tester, portal);
    expect(find.text(_text('portal_signin.password')), findsWidgets);
    expect(find.text(_text('portal_signin.certificate_method')), findsWidgets);
    await _signInWithPassword(tester);
    expect(portal.posted, [
      {'method': 'password', 'user': 'canoatesta', 'password': 'pw'},
    ]);
    expect(result.signedIn, [1]);
  });

  testWidgets('a first step that wants another shows the next step with its ways, and the code is posted without an account', (tester) async {
    final portal = _Portal();
    portal.answers
      ..add((form) {
        portal.methods = ['totp', 'recovery_code'];
        portal.next = true;
        return http.Response('', 303, headers: {'location': '/portal/login'});
      })
      ..add((form) {
        portal.session = true;
        return http.Response('', 200);
      });
    final result = await _pump(tester, portal);
    await _signInWithPassword(tester);
    expect(result.signedIn, isEmpty);
    expect(_secret('totp'), findsOneWidget);
    await _enter(tester, _secret('totp'), '123456');
    await tester.tap(_submit);
    await tester.pumpAndSettle();
    expect(portal.posted.last, {'method': 'totp', 'code': '123456'});
    expect(result.signedIn, [1]);
  });

  testWidgets('a pending sign-in the page opens on is shown at its next step, and the setup offer is said', (tester) async {
    final portal = _Portal(methods: ['totp'], next: true)..setup = 'administrator';
    await _pump(tester, portal);
    expect(_secret('totp'), findsOneWidget);
    expect(find.text(_text('portal_signin.setup_administrator')), findsOneWidget);
  });

  http.Response offered(_Portal portal) {
    portal.session = true;
    return http.Response('', 200, headers: {'portal-offer': 'certificate'});
  }

  testWidgets('a password sign-in the portal offers a certificate after asks first, and enrolling opens the certificate page', (tester) async {
    final portal = _Portal();
    portal.answers.add((form) => offered(portal));
    final opened = <Uri>[];
    final result = await _pump(tester, portal, openPage: opened.add);
    await _signInWithPassword(tester);
    expect(result.signedIn, isEmpty);
    expect(find.text(_text('portal_signin.certificate_offer')), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('certificate-offer-enrol')));
    await tester.pump();
    expect(opened, [Uri.parse('http://localhost:7890/portal/certificate')]);
    expect(result.signedIn, isEmpty);
  });

  testWidgets('declining the certificate offer goes on to the site', (tester) async {
    final portal = _Portal();
    portal.answers.add((form) => offered(portal));
    final opened = <Uri>[];
    final result = await _pump(tester, portal, openPage: opened.add);
    await _signInWithPassword(tester);
    await tester.tap(find.byKey(const ValueKey('certificate-offer-skip')));
    await tester.pump();
    expect(result.signedIn, [1]);
    expect(opened, isEmpty);
  });

  testWidgets('a sign-in with no offer goes straight to the site', (tester) async {
    final portal = _Portal();
    portal.answers.add((form) {
      portal.session = true;
      return http.Response('', 200);
    });
    final result = await _pump(tester, portal);
    await _signInWithPassword(tester);
    expect(result.signedIn, [1]);
    expect(find.text(_text('portal_signin.certificate_offer')), findsNothing);
  });

  testWidgets('a code step with a link to set one up offers the action, which opens the factor page', (tester) async {
    final portal = _Portal(methods: ['totp'], next: true)..setup = 'allowed';
    final opened = <Uri>[];
    await _pump(tester, portal, openPage: opened.add);
    expect(find.text(_text('portal_signin.setup_allowed')), findsOneWidget);
    final action = find.widgetWithText(TextButton, _text('portal_signin.setup_action'));
    expect(action, findsOneWidget);
    expect(opened, isEmpty);
    await tester.tap(action);
    await tester.pump();
    expect(opened, [Uri.parse('http://localhost:7890/portal/factor')]);
  });

  testWidgets('an administrator sets the code up: the message has no action', (tester) async {
    final portal = _Portal(methods: ['totp'], next: true)..setup = 'administrator';
    await _pump(tester, portal);
    expect(find.text(_text('portal_signin.setup_administrator')), findsOneWidget);
    expect(find.text(_text('portal_signin.setup_action')), findsNothing);
  });

  testWidgets('the offer made after a password step carries the action too', (tester) async {
    final portal = _Portal()..answers.add((form) => http.Response('', 303, headers: {'location': '/portal/login'}));
    final opened = <Uri>[];
    await _pump(tester, portal, openPage: opened.add);
    portal.methods = ['totp'];
    portal.next = true;
    portal.setup = 'allowed';
    await _signInWithPassword(tester);
    final action = find.widgetWithText(TextButton, _text('portal_signin.setup_action'));
    expect(action, findsOneWidget);
    await tester.tap(action);
    await tester.pump();
    expect(opened.single.path, '/portal/factor');
  });

  testWidgets('too many tries waits for Retry-After, with the portal\'s reason', (tester) async {
    final portal = _Portal();
    portal.answers.add((form) => _refused(429, 'too-many-attempts', more: {'retry-after': '7'}));
    final result = await _pump(tester, portal);
    await _signInWithPassword(tester);
    expect(result.signedIn, isEmpty);
    expect(find.textContaining(_text('portal_signin.reason.too_many_attempts')), findsWidgets);
    expect(find.textContaining(_text('portal_signin.wait', {'seconds': 7})), findsWidgets);
    // The countdown ends: nothing is left running.
    await tester.pump(const Duration(seconds: 8));
    await tester.pumpAndSettle();
  });

  // What each word of the portal's `Portal-Refusal` says to a person who typed a password: caney's words where they say the same, the
  // app's own where the portal tells more.
  const refusalWords = {
    'credentials': 'portal_signin.refused.password',
    'certificate-refused': 'portal_signin.refused.password',
    'certificate-absent': 'portal_signin.reason.certificate_absent',
    'certificate-unreadable': 'portal_signin.reason.certificate_unreadable',
    'certificate-expired': 'portal_signin.reason.certificate_expired',
    'certificate-unpinned': 'portal_signin.reason.certificate_not_enrolled',
    'certificate-no-account': 'portal_signin.reason.certificate_no_account',
    'certificate-several-accounts': 'portal_signin.reason.certificate_several_accounts',
    'certificate-account-differs': 'portal_signin.reason.certificate_account_differs',
    'code-wrong': 'portal_signin.refused.password',
    'passkey-refused': 'portal_signin.refused.password',
    'sign-in-ended': 'portal_signin.reason.ended',
    'too-many-attempts': 'portal_signin.reason.too_many_attempts',
    'busy': 'portal_signin.reason.busy',
    'unavailable': 'portal_signin.reason.unavailable',
    'method-not-offered': 'portal_signin.reason.not_offered',
    'origin': 'portal_signin.reason.origin',
  };

  test('every word the portal refuses with has words here', () {
    expect(refusalWords.keys.toSet(), portalReasons);
    for (final reason in portalReasons) {
      expect(PortalSignInBackend.reasonOf(reason), isNot('unknown'), reason: reason);
    }
  });

  for (final MapEntry(key: reason, value: words) in refusalWords.entries) {
    testWidgets('a refusal of $reason shows the words for it', (tester) async {
      final portal = _Portal();
      portal.answers.add((form) => _refused(reason == 'busy' || reason == 'unavailable' ? 503 : 401, reason));
      final result = await _pump(tester, portal);
      await _signInWithPassword(tester);
      expect(result.signedIn, isEmpty);
      expect(find.text(_text(words)), findsWidgets);
    });
  }

  testWidgets('a refused certificate is named under its reason, and not after the next try', (tester) async {
    final portal = _Portal();
    portal.answers
      ..add((form) => _refused(401, 'certificate-no-account', more: {'portal-certificate': 'CN%3DZo%C3%AB%2C%20O%3DExample'}))
      ..add((form) => _refused(401, 'certificate-refused', more: {'portal-certificate': '%E0%A4%A'}));
    await _pump(tester, portal);
    await _signInWithPassword(tester);
    final words = _text('portal_signin.reason.certificate_no_account');
    expect(find.text('$words\n${_text('portal_signin.certificate_sent', {'subject': 'CN=Zoë, O=Example'})}'), findsWidgets);
    await _enter(tester, _secret('password'), 'pw');
    await tester.tap(_submit);
    await tester.pumpAndSettle();
    expect(find.textContaining('Zoë'), findsNothing);
    expect(find.text(_text('portal_signin.refused.password')), findsWidgets);
  });

  testWidgets('a refused certificate is not named under a passkey try after it', (tester) async {
    final portal = _Portal(methods: ['password', 'passkey'])..unreachable.add('POST /portal/passkey');
    portal.answers.add((form) => _refused(401, 'certificate-no-account', more: {'portal-certificate': 'CN%3DZo%C3%AB'}));
    await _pump(tester, portal, passkeys: _Passkeys());
    await _signInWithPassword(tester);
    expect(find.textContaining('Zoë'), findsWidgets);
    await tester.tap(find.byKey(const ValueKey('sign-in-tab-passkey')));
    await tester.pumpAndSettle();
    await tester.tap(_submit);
    await tester.pumpAndSettle();
    expect(find.text(_text('portal_signin.unreachable')), findsWidgets);
    expect(find.textContaining('Zoë'), findsNothing);
  });

  testWidgets('a refusal with a word the app does not know, or none, says the sign-in failed', (tester) async {
    final portal = _Portal();
    portal.answers.add((form) => _refused(401, 'something-new'));
    await _pump(tester, portal);
    await _signInWithPassword(tester);
    expect(find.text(_text('portal_signin.unknown_reason')), findsWidgets);
  });

  testWidgets('busy is a refusal that can be tried again', (tester) async {
    final portal = _Portal();
    portal.answers
      ..add((form) => _refused(503, 'busy'))
      ..add((form) {
        portal.session = true;
        return http.Response('', 200);
      });
    final result = await _pump(tester, portal);
    await _signInWithPassword(tester);
    expect(find.text(_text('portal_signin.reason.busy')), findsWidgets);
    await _enter(tester, _secret('password'), 'pw');
    await tester.tap(_submit);
    await tester.pumpAndSettle();
    expect(result.signedIn, [1]);
  });

  for (final (refusal, words) in [('unavailable', 'portal_signin.reason.unavailable'), ('busy', 'portal_signin.reason.busy'), (null, 'portal_signin.unreachable')]) {
    testWidgets('a portal that offers no way in and answers ${refusal ?? 'no word'} says so', (tester) async {
      final portal = _Portal()
        ..methodsStatus = 503
        ..methodsRefusal = refusal;
      await _pump(tester, portal);
      expect(find.text(_text(words)), findsOneWidget);
      expect(find.text(_text('portal_signin.retry')), findsOneWidget);
    });
  }

  testWidgets('a portal that cannot offer a way in is asked again on a tap', (tester) async {
    final portal = _Portal()
      ..methodsStatus = 503
      ..methodsRefusal = 'unavailable';
    await _pump(tester, portal);
    portal
      ..methodsStatus = 200
      ..session = true;
    await tester.tap(find.text(_text('portal_signin.retry')));
    await tester.pump(const Duration(milliseconds: 50));
    expect(portal.asked.where((each) => each == 'GET /portal/session').length, 2);
  });

  group('a sign-in that ended between its steps starts again at the first', () {
    // A password passed and the portal waits for a code.
    _Portal waiting() {
      final portal = _Portal();
      portal.answers.add((form) {
        portal.methods = ['totp'];
        portal.next = true;
        return http.Response('', 303, headers: {'location': '/portal/login'});
      });
      return portal;
    }

    Future<void> toTheCode(WidgetTester tester, _Portal portal) async {
      await _pump(tester, portal);
      await _signInWithPassword(tester);
      expect(_secret('totp'), findsOneWidget);
    }

    testWidgets('its tries are used up: the refusal of the last code says the sign-in ended', (tester) async {
      final portal = waiting();
      portal.answers.add((form) {
        // The portal ended the sign-in with this try, and answers the first step again.
        portal.methods = ['password'];
        portal.next = false;
        return _refused(401, 'code-wrong');
      });
      await toTheCode(tester, portal);
      await _enter(tester, _secret('totp'), '000000');
      await tester.tap(_submit);
      await tester.pumpAndSettle();
      expect(_account, findsOneWidget);
      expect(_secret('password'), findsOneWidget);
      expect(_secret('totp'), findsNothing);
      expect(find.text(_text('portal_signin.reason.ended')), findsWidgets);
    });

    testWidgets('its last try was a certificate: the reason and the certificate are named with the end', (tester) async {
      final portal = _Portal()..certificate = true;
      portal.answers
        ..add((form) {
          portal.methods = ['certificate'];
          portal.next = true;
          return http.Response('', 303, headers: {'location': '/portal/login'});
        })
        ..add((form) {
          portal.methods = ['password'];
          portal.next = false;
          return _refused(401, 'certificate-no-account', more: {'portal-certificate': 'CN%3DZo%C3%AB'});
        });
      await _pump(tester, portal);
      await _signInWithPassword(tester);
      await tester.tap(_submit);
      await tester.pumpAndSettle();
      expect(_secret('password'), findsOneWidget);
      final words = [
        _text('portal_signin.reason.ended'),
        _text('portal_signin.reason.certificate_no_account'),
        _text('portal_signin.certificate_sent', {'subject': 'CN=Zoë'}),
      ];
      expect(find.text(words.join('\n')), findsWidgets);
    });

    testWidgets('a code that is only wrong keeps the step and says so', (tester) async {
      final portal = waiting();
      portal.answers.add((form) => _refused(401, 'code-wrong'));
      await toTheCode(tester, portal);
      await _enter(tester, _secret('totp'), '000000');
      await tester.tap(_submit);
      await tester.pumpAndSettle();
      expect(_secret('totp'), findsOneWidget);
      expect(find.text(_text('portal_signin.refused.totp')), findsWidgets);
    });

    testWidgets('the portal restarted: it knows no such sign-in, and the first step comes back with the reason', (tester) async {
      final portal = waiting();
      portal.answers.add((form) {
        portal.methods = ['password'];
        portal.next = false;
        return _refused(401, 'sign-in-ended');
      });
      await toTheCode(tester, portal);
      await _enter(tester, _secret('totp'), '123456');
      await tester.tap(_submit);
      await tester.pumpAndSettle();
      expect(_secret('password'), findsOneWidget);
      expect(find.text(_text('portal_signin.reason.ended')), findsWidgets);
    });

    testWidgets('the time is over: the first step comes back, saying so, with no call to end the sign-in', (tester) async {
      final portal = _Portal(methods: ['totp'], next: true)..endsIn = 30;
      await _pump(tester, portal);
      expect(_secret('totp'), findsOneWidget);
      portal
        ..methods = ['password']
        ..next = false;
      await tester.pump(const Duration(seconds: 31));
      await tester.pumpAndSettle();
      expect(_secret('password'), findsOneWidget);
      expect(_account, findsOneWidget);
      expect(find.text(_text('portal_signin.time_up')), findsWidgets);
      expect(portal.posted, isEmpty);
    });

    testWidgets('start again ends the pending sign-in and asks for the first step', (tester) async {
      final portal = _Portal(methods: ['totp'], next: true);
      await _pump(tester, portal);
      portal
        ..methods = ['password']
        ..next = false;
      portal.answers.add((form) => http.Response('', 200));
      await tester.tap(find.byKey(const ValueKey('sign-in-start-again')));
      await tester.pumpAndSettle();
      expect(portal.posted, [
        {'method': 'cancel'},
      ]);
      expect(_secret('password'), findsOneWidget);
    });
  });

  group('a portal that does not answer is not a refusal', () {
    testWidgets('no way in can be asked for: the page says it cannot reach the portal and tries again on a tap', (tester) async {
      final portal = _Portal()..unreachable.add('GET /portal/session');
      await _pump(tester, portal);
      expect(find.text(_text('portal_signin.unreachable')), findsOneWidget);
      expect(_account, findsNothing);
      portal.unreachable.clear();
      await tester.tap(find.text(_text('portal_signin.retry')));
      await tester.pumpAndSettle();
      expect(_account, findsOneWidget);
    });

    testWidgets('a step that gets no answer keeps what was typed and the step, and says the portal is out of reach', (tester) async {
      final portal = _Portal(methods: ['totp'], next: true)..unreachable.add('POST /portal/login');
      await _pump(tester, portal);
      await _enter(tester, _secret('totp'), '123456');
      await tester.tap(_submit);
      await tester.pumpAndSettle();
      expect(_secret('totp'), findsOneWidget);
      expect(find.text(_text('portal_signin.unreachable')), findsWidgets);
      expect(find.text(_text('portal_signin.refused.totp')), findsNothing);
      expect(portal.asked.where((each) => each == 'POST /portal/login').length, 1);
    });
  });

  testWidgets('a certificate on a later step is asked for the account the password named', (tester) async {
    final portal = _Portal()..certificate = true;
    portal.answers
      ..add((form) {
        portal.methods = ['certificate'];
        portal.next = true;
        return http.Response('', 303, headers: {'location': '/portal/login'});
      })
      ..add((form) {
        portal.session = true;
        return http.Response('', 200);
      });
    final result = await _pump(tester, portal);
    await _enter(tester, _account, 'ana');
    await _enter(tester, _secret('password'), 'pw');
    await tester.tap(_submit);
    await tester.pumpAndSettle();
    expect(_account, findsNothing);
    await tester.tap(_submit);
    await tester.pumpAndSettle();
    expect(portal.posted.last, {'method': 'certificate', 'user': 'ana'});
    expect(result.signedIn, [1]);
  });

  testWidgets('a certificate the request did not carry is left out of the ways in', (tester) async {
    final portal = _Portal(methods: ['password', 'certificate'])..certificate = false;
    await _pump(tester, portal);
    expect(find.byKey(const ValueKey('sign-in-tab-certificate')), findsNothing);
    expect(_secret('password'), findsOneWidget);
  });

  testWidgets('the fields keep the names a password manager reads, and the account stays at a step with a code', (tester) async {
    final portal = _Portal();
    portal.answers.add((form) {
      portal.methods = ['totp'];
      portal.next = true;
      return http.Response('', 303, headers: {'location': '/portal/login'});
    });
    await _pump(tester, portal);
    expect(tester.widget<TextField>(_account).autofillHints, contains(AutofillHints.username));
    expect(tester.widget<TextField>(_secret('password')).autofillHints, contains(AutofillHints.password));
    expect(find.bySemanticsLabel(_text('portal_signin.account')), findsWidgets);
    await _signInWithPassword(tester);
    // The account is not asked again, and the step says whose sign-in it goes on with.
    expect(_account, findsNothing);
    expect(find.text(_text('portal_signin.as', {'account': 'canoatesta'})), findsWidgets);
    expect(tester.widget<TextField>(_secret('totp')).autofillHints, contains(AutofillHints.oneTimeCode));
  });

  testWidgets('the words are in the person\'s language', (tester) async {
    final portal = _Portal(methods: ['password', 'certificate']);
    portal.answers.add((form) => _refused(401, 'credentials'));
    tester.view.physicalSize = const Size(800, 900);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        builder: (context, child) => AppTextHost(language: 'es', child: child!),
        home: PortalSignInPage(client: PortalSignInClient(base: _base, client: portal.client), onSignedIn: () {}, onHandoff: (_) {}),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('Contraseña'), findsWidgets);
    expect(find.text('Certificado'), findsWidgets);
    await _signInWithPassword(tester);
    expect(find.text('No se aceptó la cuenta o la contraseña.'), findsWidgets);
  });

  testWidgets('where caney says the same, the words are caney\'s', (tester) async {
    late SignInStrings ours;
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) {
            ours = portalSignInStrings(context);
            return const SizedBox();
          },
        ),
      ),
    );
    const theirs = SignInStrings();
    // What only the app says, because the portal tells more than caney's words do (`certificate_absent` and the rest) or the app's own
    // screen words it so (the heading of a continued sign-in, shown without the account).
    expect(ours.heading, theirs.heading);
    expect(ours.account, theirs.account);
    expect(ours.password, theirs.password);
    expect(ours.code, theirs.code);
    expect(ours.recoveryCode, theirs.recoveryCode);
    expect(ours.submit, theirs.submit);
    expect(ours.working, theirs.working);
    expect(ours.signedIn, theirs.signedIn);
    expect(ours.signingInAs('ana'), theirs.signingInAs('ana'));
    expect(ours.chooseMethod, theirs.chooseMethod);
    expect(ours.waitMessage, theirs.waitMessage);
    expect(ours.waitCountdown(1), theirs.waitCountdown(1));
    expect(ours.waitCountdown(7), theirs.waitCountdown(7));
    expect(ours.failed, theirs.failed);
    expect(ours.certificateNote, theirs.certificateNote);
    expect(ours.certificateButton, theirs.certificateButton);
    expect(ours.certificateRetry, theirs.certificateRetry);
    expect(ours.passkeyButton, theirs.passkeyButton);
    expect(ours.passkeyUnavailable, theirs.passkeyUnavailable);
    expect(ours.passkeyCancelled, theirs.passkeyCancelled);
    expect(ours.passkeySite, theirs.passkeySite);
    expect(ours.showPassword, theirs.showPassword);
    expect(ours.hidePassword, theirs.hidePassword);
    expect(ours.startAgain, theirs.startAgain);
    expect(ours.proxyNote, theirs.proxyNote);
    expect(ours.proxyButton, theirs.proxyButton);
    expect(ours.certificateMethod, theirs.certificateMethod);
    expect(ours.proxyMethod, theirs.proxyMethod);
    expect(ours.passkeyMethod, theirs.passkeyMethod);
    expect(ours.loading, theirs.loading);
    expect(ours.unreachable, theirs.unreachable);
    expect(ours.retry, theirs.retry);
    expect(ours.nothingSetUp, theirs.nothingSetUp);
    expect(ours.notUsable, theirs.notUsable);
    expect(ours.timeUp, theirs.timeUp);
    expect(ours.setupAllowed, theirs.setupAllowed);
    expect(ours.setupAction, theirs.setupAction);
    expect(ours.setupAdministrator, theirs.setupAdministrator);
    expect(ours.unknownReason, theirs.unknownReason);
    expect(ours.continuing, theirs.continuing);
    expect(ours.certificateMissing, theirs.certificateMissing);
    for (final reason in ['ended', 'not_offered', 'too_many_attempts', 'unavailable', 'no_certificate', 'certificate_expired', 'certificate_not_enrolled', 'disabled']) {
      expect(ours.refusal(reason, null), theirs.refusal(reason, null), reason: reason);
    }
    for (final kind in SignInMethodKind.values) {
      expect(ours.refusal('failed', kind), theirs.refusal('failed', kind), reason: kind.id);
    }
    expect(ours.refusal('something-new', null), isNull);
  });

  group('after the sign-in, the page goes where the person asked, on this site only', () {
    final base = Uri.parse('https://work.example/canoa/');
    test('an address of the site is opened, without the fragment that would keep the browser on this page', () {
      expect(landingAfterSignIn(base, Uri.parse('https://work.example/canoa/?mode=chat#/')), Uri.parse('https://work.example/canoa/?mode=chat'));
      expect(landingAfterSignIn(base, Uri.parse('https://work.example/canoa/#/')).toString(), base.toString());
    });
    test('the portal\'s own pages and the base itself go to the base', () {
      expect(landingAfterSignIn(base, Uri.parse('https://work.example/canoa/portal/login')), base);
      expect(landingAfterSignIn(base, base), base);
    });
    test('another origin, another port, another scheme and another path are not opened', () {
      expect(landingAfterSignIn(base, Uri.parse('https://elsewhere.example/canoa/')), base);
      expect(landingAfterSignIn(base, Uri.parse('https://work.example:8443/canoa/')), base);
      expect(landingAfterSignIn(base, Uri.parse('http://work.example/canoa/')), base);
      expect(landingAfterSignIn(base, Uri.parse('https://work.example/other/')), base);
    });
    test('an Office dialog\'s address is the site\'s, and one of another origin is not opened', () {
      expect(handoffAddress(base, '/office/dialog.html#done=x'), Uri.parse('https://work.example/office/dialog.html#done=x'));
      expect(handoffAddress(base, 'https://elsewhere.example/x'), base);
      expect(handoffAddress(base, '//elsewhere.example/x'), base);
    });
  });

  testWidgets('an Office dialog\'s answer names where the page goes next', (tester) async {
    final portal = _Portal();
    portal.answers.add((form) => http.Response('', 200, headers: {'portal-handoff': '/office/signin#done'}));
    final result = await _pump(tester, portal);
    await _signInWithPassword(tester);
    expect(result.handoff, ['/office/signin#done']);
    expect(result.signedIn, isEmpty);
  });

  testWidgets('a passkey asks the portal for a challenge, signs it, and posts the answer as WebAuthn JSON', (tester) async {
    final portal = _Portal(methods: ['passkey']);
    portal.answers.add((form) {
      portal.session = true;
      return http.Response('', 200);
    });
    final passkeys = _Passkeys();
    final result = await _pump(tester, portal, passkeys: passkeys);
    await tester.tap(find.byKey(const ValueKey('sign-in-submit')));
    await tester.pumpAndSettle();
    expect(passkeys.requests.single.challenge, 'Y2hhbGxlbmdl');
    expect(passkeys.requests.single.rpId, 'localhost');
    expect(passkeys.requests.single.origin, 'http://localhost:7890');
    expect(passkeys.requests.single.allowCredentials, ['AQID']);
    expect(portal.posted.single['method'], 'passkey');
    final answer = jsonDecode(portal.posted.single['answer']!) as Map<String, Object?>;
    expect(answer['id'], 'id');
    expect(answer['type'], 'public-key');
    expect((answer['response']! as Map<String, Object?>)['clientDataJSON'], 'client');
    expect(result.signedIn, [1]);
  });

  testWidgets('a challenge that names no relying party is asked for the site of the portal\'s own address', (tester) async {
    final portal = _Portal(methods: ['passkey'], rpId: null);
    portal.answers.add((form) {
      portal.session = true;
      return http.Response('', 200);
    });
    final passkeys = _Passkeys();
    await _pump(tester, portal, passkeys: passkeys);
    await tester.tap(find.byKey(const ValueKey('sign-in-submit')));
    await tester.pumpAndSettle();
    // The origin is what the authenticator takes the site from, so none is made up for it.
    expect(passkeys.requests.single.rpId, isNull);
    expect(passkeys.requests.single.origin, 'http://localhost:7890');
  });

  testWidgets('a challenge the device refuses for its site says so and posts nothing', (tester) async {
    final portal = _Portal(methods: ['passkey'], rpId: 'bank.example');
    final passkeys = _Passkeys(refusal: const PasskeySiteRefused());
    final result = await _pump(tester, portal, passkeys: passkeys);
    await tester.tap(find.byKey(const ValueKey('sign-in-submit')));
    await tester.pumpAndSettle();
    // What the device checks the named site against is the address the app talks to, not one the portal names.
    expect(passkeys.requests.single.origin, 'http://localhost:7890');
    expect(passkeys.requests.single.rpId, 'bank.example');
    expect(find.text(const SignInStrings().passkeySite), findsWidgets);
    expect(portal.posted, isEmpty);
    expect(result.signedIn, isEmpty);
  });
}

final class _Passkeys implements PasskeyAuthenticator {
  _Passkeys({this.refusal});

  /// What it throws instead of signing.
  final Exception? refusal;

  @override
  bool get available => true;
  final requests = <PasskeyRequest>[];

  @override
  Future<PasskeyAssertion> get(PasskeyRequest request) async {
    requests.add(request);
    if (refusal case final refusal?) throw refusal;
    return const PasskeyAssertion(id: 'id', rawId: 'raw', authenticatorData: 'auth', clientDataJson: 'client', signature: 'sig');
  }
}
