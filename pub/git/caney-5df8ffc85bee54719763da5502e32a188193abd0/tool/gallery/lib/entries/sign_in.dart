import 'package:caney/caney.dart';
import 'package:material_ui/material_ui.dart';

import '../entry.dart';

const signInEntries = [
  GalleryEntry(
    'screen',
    'Screen',
    widgets: {'SignInScreen'},
    builder: screen,
    size: Size(900, 640),
    padded: false,
  ),
  GalleryEntry(
    'key',
    'A key alone',
    widgets: {'SignInScreen'},
    builder: keyAlone,
    size: Size(900, 640),
    padded: false,
  ),
  GalleryEntry(
    'flow',
    'Flow over a server',
    widgets: {'SignInFlow'},
    builder: flow,
    size: Size(900, 640),
    padded: false,
  ),
  GalleryEntry(
    'ticket',
    "The computer's ticket, then an account",
    widgets: {'SignInFlow'},
    builder: ticket,
    size: Size(900, 640),
    padded: false,
  ),
  GalleryEntry(
    'leaving',
    'A sign-out that did not go through',
    widgets: {'SignOutFlow'},
    builder: leaving,
    size: Size(900, 640),
    padded: false,
  ),
  GalleryEntry(
    'backdrop',
    'Background alone',
    widgets: {'SignInBackdrop'},
    builder: backdrop,
    size: Size(640, 320),
    padded: false,
  ),
];

//> screen
Widget screen(BuildContext context) => SignInScreen(
  brand: const SignInBrand(name: 'Observatory'),
  background: const SignInBackground.gradient(dusk),
  methods: const [
    SignInMethod(SignInMethodKind.password, 'Password'),
    SignInMethod(SignInMethodKind.passkey, 'Passkey'),
    SignInMethod(SignInMethodKind.certificate, 'Card'),
  ],
  callbacks: SignInCallbacks(
    password: (account, password) =>
        const SignInRefused('That name or password is not right.'),
    passkey: (account, authenticator) => const SignInWait(20),
    certificate: (account) => const SignInRefused('No card was found.'),
  ),
);

const dusk = SignInGradient(
  light: [Color(0xFFDCE8F5), Color(0xFF9DB9D6)],
  dark: [Color(0xFF14202E), Color(0xFF2B4A69)],
);
//<

//> key
Widget keyAlone(BuildContext context) => SignInScreen(
  brand: const SignInBrand(name: 'Observatory'),
  background: const SignInBackground.gradient(dusk),
  methods: const [
    SignInMethod(SignInMethodKind.accessKey, 'Access key'),
    SignInMethod(SignInMethodKind.account, 'Name only'),
  ],
  fields: [
    SignInField(
      id: 'device',
      label: 'What this device is called',
      value: 'This computer',
      onChanged: (name) {},
    ),
  ],
  callbacks: SignInCallbacks(
    accessKey: (account, key) => const SignInRefused('That key is not right.'),
    account: (account) => const SignedIn(),
  ),
);
//<

//> flow
Widget flow(BuildContext context) => Held(
  Server.new,
  builder: (context, server, _) => SignInFlow(
    backend: server,
    brand: const SignInBrand(name: 'Observatory'),
    onSignedIn: () => ShellNotices.maybeOf(context)?.show('Signed in'),
  ),
);

/// Asks for a password, then for a code: any password, and the code 000000.
class Server extends SignInBackend {
  @override
  Future<SignInOffer?> offer() async =>
      const SignInOffer(methods: ['password']);

  @override
  Future<SignInAnswer> password(String account, String password) async =>
      const SignInMore(SignInOffer(methods: ['totp'], next: true));

  @override
  Future<SignInAnswer> code(String code, {required bool recovery}) async =>
      code == '000000' ? const SignInDone() : const SignInDenied('failed');
}
//<

//> ticket
Widget ticket(BuildContext context) => Held(
  Domain.new,
  builder: (context, domain, _) => SignInFlow(
    backend: domain,
    brand: const SignInBrand(name: 'Observatory'),
    onSignedIn: () => ShellNotices.maybeOf(context)?.show('Signed in'),
  ),
);

/// Takes the computer's ticket, then asks for the password of an account
/// the ticket did not name.
class Domain extends SignInBackend {
  @override
  Future<SignInOffer?> offer() async =>
      const SignInOffer(methods: ['negotiate', 'proxy']);

  @override
  Future<SignInAnswer> negotiate() async => const SignInMore(
    SignInOffer(
      methods: ['password'],
      next: true,
      asksAccount: true,
      endsIn: Duration(minutes: 5),
    ),
  );

  @override
  Future<SignInAnswer> password(String account, String password) async =>
      const SignInDone();
}
//<

//> leaving
Widget leaving(BuildContext context) => Held(
  Session.new,
  builder: (context, session, _) => SignOutFlow(
    signOut: session.end,
    brand: const SignInBrand(name: 'Observatory'),
    onSignedOut: () => ShellNotices.maybeOf(context)?.show('Signed out'),
  ),
);

/// Its server does not answer the first time.
class Session {
  var _asked = 0;

  Future<void> end(Future<void> givenUp) async {
    if (_asked++ == 0) throw StateError('no answer');
  }
}
//<

//> backdrop
Widget backdrop(BuildContext context) => SignInBackdrop(
  background: const SignInBackground.gradient(dusk),
  brightness: Theme.of(context).brightness,
  base: LookTokens.of(context).bg,
  child: const Center(child: Text('Behind a page of the app\'s own')),
);

//<
