import 'dart:async';

import 'package:caney/sign_in.dart';
import 'package:material_ui/material_ui.dart';

import '../brand.dart';
import '../l10n/app_text.dart';
import '../theme/canoa_mark.dart';
import '../theme/look.dart';
import 'navigate.dart';
import 'portal_sign_in.dart';
import 'portal_sign_in_backend.dart';

/// The app's own words for caney's sign-in flow, in the person's language: caney's wording where it says the same, translated, and the
/// app's own for what the portal says beyond it (a certificate the browser did not send, one it could not read, a busy portal).
SignInStrings portalSignInStrings(BuildContext context, {String? Function()? certificateSubject, String? Function()? endedBy}) => SignInStrings(
  heading: context.t('portal_signin.heading'),
  account: context.t('portal_signin.account'),
  password: context.t('portal_signin.password'),
  code: context.t('portal_signin.code'),
  recoveryCode: context.t('portal_signin.recovery_code'),
  submit: context.t('portal_signin.submit'),
  working: context.t('portal_signin.working'),
  signedIn: context.t('portal_signin.signed_in'),
  signingInAs: (account) => context.t('portal_signin.as', {'account': account}),
  chooseMethod: context.t('portal_signin.choose'),
  waitMessage: context.t('portal_signin.reason.too_many_attempts'),
  waitCountdown: (seconds) => context.t(seconds == 1 ? 'portal_signin.wait_one' : 'portal_signin.wait', {'seconds': seconds}),
  failed: context.t('portal_signin.failed'),
  certificateNote: context.t('portal_signin.certificate_note'),
  certificateButton: context.t('portal_signin.certificate_button'),
  certificateRetry: context.t('portal_signin.certificate_retry'),
  passkeyButton: context.t('portal_signin.passkey_button'),
  passkeyUnavailable: context.t('portal_signin.passkey_unavailable'),
  passkeyCancelled: context.t('portal_signin.passkey_cancelled'),
  passkeySite: context.t('portal_signin.passkey_site'),
  showPassword: context.t('portal_signin.show_password'),
  hidePassword: context.t('portal_signin.hide_password'),
  startAgain: context.t('portal_signin.start_again'),
  proxyNote: context.t('portal_signin.proxy_note'),
  proxyButton: context.t('portal_signin.proxy_button'),
  certificateMethod: context.t('portal_signin.certificate_method'),
  proxyMethod: context.t('portal_signin.proxy_method'),
  passkeyMethod: context.t('portal_signin.passkey_method'),
  loading: context.t('portal_signin.loading'),
  unreachable: context.t('portal_signin.unreachable'),
  retry: context.t('portal_signin.retry'),
  nothingSetUp: context.t('portal_signin.nothing_set_up'),
  notUsable: context.t('portal_signin.not_usable'),
  timeUp: context.t('portal_signin.time_up'),
  setupAllowed: context.t('portal_signin.setup_allowed'),
  setupAction: context.t('portal_signin.setup_action'),
  setupAdministrator: context.t('portal_signin.setup_administrator'),
  unknownReason: context.t('portal_signin.unknown_reason'),
  continuing: context.t('portal_signin.continuing'),
  certificateMissing: context.t('portal_signin.certificate_missing'),
  refusal: (reason, method) {
    final words = portalRefusalText(context, reason, method);
    final subject = certificateSubject?.call();
    final ended = endedBy?.call();
    if (words == null || (reason == 'ended' && ended == null)) return words;
    return [
      words,
      if (reason == 'ended') ?portalRefusalText(context, ended!, SignInMethodKind.certificate),
      if (subject != null) context.t('portal_signin.certificate_sent', {'subject': subject}),
    ].join('\n');
  },
);

/// The words for a reason of [PortalSignInBackend] (caney's, and the app's own `certificate_absent`, `certificate_unreadable`,
/// `certificate_no_account`, `certificate_several_accounts`, `certificate_account_differs`, `busy`, `origin` and `unreachable`); null for a word the app has none for.
String? portalRefusalText(BuildContext context, String reason, SignInMethodKind? method) => switch (reason) {
  'failed' => context.t(method == null ? 'portal_signin.failed' : 'portal_signin.refused.${method.id}'),
  'unreachable' => context.t('portal_signin.unreachable'),
  'ended' ||
  'not_offered' ||
  'too_many_attempts' ||
  'unavailable' ||
  'no_certificate' ||
  'certificate_expired' ||
  'certificate_not_enrolled' ||
  'disabled' ||
  'certificate_absent' ||
  'certificate_unreadable' ||
  'certificate_no_account' ||
  'certificate_several_accounts' ||
  'certificate_account_differs' ||
  'busy' ||
  'origin' => context.t('portal_signin.reason.$reason'),
  _ => null,
};

/// The sign-in a portal asks for before it gives the app: caney's `SignInFlow` over [PortalSignInBackend], the portal's own form and
/// status codes. It says [onSignedIn] once a session holds, or [onHandoff] with the address an Office dialog goes to.
class PortalSignInPage extends StatefulWidget {
  const PortalSignInPage({super.key, required this.client, required this.onSignedIn, required this.onHandoff, this.passkeys, this.openPage});

  final PortalSignInClient client;
  final VoidCallback onSignedIn;
  final void Function(String to) onHandoff;

  /// The platform's passkeys, caney's own when null.
  final PasskeyAuthenticator? passkeys;

  /// Opens one of the portal's own pages (`/portal/factor`): in this tab by the browser's navigation when null, and where this page
  /// has no browser tab to go on in (the desktop app), however the app's own code carries the sign-in there.
  final FutureOr<void> Function(Uri address)? openPage;

  @override
  State<PortalSignInPage> createState() => _PortalSignInPageState();
}

class _PortalSignInPageState extends State<PortalSignInPage> {
  late PortalSignInBackend _backend = PortalSignInBackend(widget.client);

  /// The portal offered to pin the certificate the browser presented: [_offering] once the sign-in is done and the person is asked.
  bool _offering = false;

  @override
  void didUpdateWidget(PortalSignInPage old) {
    super.didUpdateWidget(old);
    if (!identical(old.client, widget.client)) _backend = PortalSignInBackend(widget.client);
  }

  void _open(String path) =>
      unawaited(Future<void>.sync(() => (widget.openPage ?? navigateTo)(widget.client.base.resolve(path))));

  void _signedIn() {
    if (_backend.offersCertificate && !_offering) {
      setState(() => _offering = true);
      return;
    }
    _goOn();
  }

  void _goOn() {
    final to = _backend.handoff;
    if (to != null) {
      widget.onHandoff(to);
    } else {
      widget.onSignedIn();
    }
  }

  @override
  Widget build(BuildContext context) {
    if (_offering) {
      return _Offer(
        text: context.t('portal_signin.certificate_offer'),
        enrol: context.t('portal_signin.certificate_enrol'),
        skip: context.t('portal_signin.certificate_skip'),
        onEnrol: () => _open('portal/certificate'),
        onSkip: _goOn,
      );
    }
    return SignInFlow(
      backend: _backend,
      brand: SignInBrand(
        name: Brand.name,
        wordmark: Builder(
          builder: (context) {
            final scheme = Theme.of(context).colorScheme;
            return Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                CanoaMark(size: 56, color: scheme.primary),
                const SizedBox(height: 8),
                Text(Brand.name, style: Theme.of(context).textTheme.titleLarge),
              ],
            );
          },
        ),
      ),
      strings: portalSignInStrings(context, certificateSubject: () => _backend.certificateSubject, endedBy: () => _backend.endedBy),
      passkeys: widget.passkeys,
      onSetUp: () => _open('portal/factor'),
      onSignedIn: _signedIn,
    );
  }
}

/// The step after a password sign-in whose certificate the account does not use yet: pin it now, or go on to the site.
class _Offer extends StatelessWidget {
  const _Offer({required this.text, required this.enrol, required this.skip, required this.onEnrol, required this.onSkip});

  final String text;
  final String enrol;
  final String skip;
  final VoidCallback onEnrol;
  final VoidCallback onSkip;

  @override
  Widget build(BuildContext context) => Scaffold(
    body: Center(
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 420),
        child: Padding(
          padding: const EdgeInsets.all(24),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Semantics(liveRegion: true, child: Text(text, textAlign: TextAlign.center)),
              const SizedBox(height: 16),
              FilledButton(key: const ValueKey('certificate-offer-enrol'), onPressed: onEnrol, child: Text(enrol)),
              const SizedBox(height: 8),
              TextButton(key: const ValueKey('certificate-offer-skip'), onPressed: onSkip, child: Text(skip)),
            ],
          ),
        ),
      ),
    ),
  );
}

/// The whole app of a page whose portal has nobody signed in: the app's own theme, in the person's language, around [PortalSignInPage].
class PortalSignInApp extends StatelessWidget {
  const PortalSignInApp({super.key, required this.client, required this.onSignedIn, required this.onHandoff, this.passkeys, this.openPage});

  final PortalSignInClient client;
  final VoidCallback onSignedIn;
  final void Function(String to) onHandoff;
  final PasskeyAuthenticator? passkeys;
  final FutureOr<void> Function(Uri address)? openPage;

  @override
  Widget build(BuildContext context) => MaterialApp(
    title: Brand.name,
    debugShowCheckedModeBanner: false,
    theme: canoaLook.theme(Brightness.light),
    darkTheme: canoaLook.theme(Brightness.dark),
    themeMode: ThemeMode.system,
    builder: (context, child) => AppTextHost(language: null, child: child ?? const SizedBox.shrink()),
    home: PortalSignInPage(client: client, onSignedIn: onSignedIn, onHandoff: onHandoff, passkeys: passkeys, openPage: openPage),
  );
}
