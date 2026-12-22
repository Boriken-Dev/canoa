import 'dart:async';

import 'package:caney/sign_in.dart';
import 'package:material_ui/material_ui.dart';

import '../brand.dart';
import '../l10n/app_text.dart';
import '../theme/canoa_mark.dart';
import '../theme/look.dart';
import 'navigate.dart';
import 'portal_sign_in.dart';

/// The app's own words for caney's sign-in screen, in the person's language.
SignInStrings portalSignInStrings(BuildContext context) => SignInStrings(
  heading: context.t('portal_signin.heading'),
  account: context.t('portal_signin.account'),
  password: context.t('portal_signin.password'),
  code: context.t('portal_signin.code'),
  recoveryCode: context.t('portal_signin.recovery_code'),
  submit: context.t('portal_signin.submit'),
  working: context.t('portal_signin.working'),
  signedIn: context.t('portal_signin.signed_in'),
  signingInAs: (account) => account.isEmpty ? context.t('portal_signin.continuing') : context.t('portal_signin.as', {'account': account}),
  chooseMethod: context.t('portal_signin.choose'),
  waitMessage: context.t('portal_signin.reason.too-many-attempts'),
  waitCountdown: (seconds) => context.t(seconds == 1 ? 'portal_signin.wait_one' : 'portal_signin.wait', {'seconds': seconds}),
  failed: context.t('portal_signin.failed'),
  certificateNote: context.t('portal_signin.certificate_note'),
  certificateRetry: context.t('portal_signin.certificate_retry'),
  passkeyButton: context.t('portal_signin.passkey_button'),
  passkeyUnavailable: context.t('portal_signin.passkey_unavailable'),
  passkeyCancelled: context.t('portal_signin.passkey_cancelled'),
  showPassword: context.t('portal_signin.show_password'),
  hidePassword: context.t('portal_signin.hide_password'),
  startAgain: context.t('portal_signin.start_again'),
);

/// What the app says for a reason of the portal's `Portal-Refusal` header.
String portalReasonText(BuildContext context, String reason) =>
    context.t(portalReasons.contains(reason) ? 'portal_signin.reason.$reason' : 'portal_signin.reason.$unknownReason');

/// The sign-in a portal asks for before it gives the app: caney's screen over the portal's own form and status codes. It asks
/// `GET /portal/session` (a session means nothing to ask) and `GET /portal/methods`, posts `POST /portal/login`, and says
/// [onSignedIn] once a session holds, or [onHandoff] with the address an Office dialog goes to.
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
  PortalState? _state;
  SignInNotice? _notice;
  String? _handoff;
  Object? _failure;

  /// The portal offered to pin the certificate the browser presented: [_offering] once the sign-in is done and the person is asked.
  bool _offer = false;
  bool _offering = false;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  Future<void> _load() async {
    setState(() {
      _failure = null;
      _state = null;
    });
    try {
      final state = await widget.client.state();
      if (!mounted) return;
      if (state is PortalHasSession) {
        widget.onSignedIn();
        return;
      }
      setState(() => _state = state);
    } on Object catch (error) {
      if (mounted) setState(() => _failure = error);
    }
  }

  List<SignInMethod> _methods(List<String> ids) => [
    for (final id in ids)
      if (SignInMethodKind.fromId(id) case final kind?) SignInMethod(kind, context.t('portal_signin.method.${kind.id}')),
  ];

  /// `link` offers the page that sets a code up; `administrator` only says whose it is to do.
  SignInNotice? _setupNotice(String? setup) => switch (setup) {
    'link' => SignInNotice(
      message: context.t('portal_signin.setup_link'),
      error: false,
      action: SignInNoticeAction(
        label: context.t('portal_signin.setup_action'),
        onPressed: () => unawaited(Future<void>.sync(() => (widget.openPage ?? navigateTo)(widget.client.base.resolve('portal/factor')))),
      ),
    ),
    'administrator' => SignInNotice(message: context.t('portal_signin.setup_administrator'), error: false),
    _ => null,
  };

  SignInResult _result(PortalOutcome outcome, String? account) {
    switch (outcome) {
      case PortalIn(:final offerCertificate):
        _offer = offerCertificate;
        return const SignedIn();
      case PortalHandoff(:final to):
        _handoff = to;
        return const SignedIn();
      case PortalNeedsStep(:final methods, :final setup):
        final shown = _methods(methods);
        if (shown.isEmpty) return SignInRefused(portalReasonText(context, 'unavailable'));
        setState(() {
          _notice = _setupNotice(setup);
        });
        return SignInNextStep(shown, account: account);
      case PortalRefused(:final reason):
        return SignInRefused(portalReasonText(context, reason));
      case PortalMustWait(:final seconds, :final reason):
        return SignInWait(seconds, message: portalReasonText(context, reason));
    }
  }

  Future<SignInResult> _form(String account, Map<String, String> form) async =>
      _result(await widget.client.submit({...form, if (account.isNotEmpty) 'user': account}), account);

  Future<SignInResult> _password(String account, String password) => _form(account, {'method': 'password', 'password': password});

  Future<SignInResult> _code(String method, String account, String code) async {
    // A step after the first names no account in its form: the portal knows whose it is.
    return _result(await widget.client.submit({'method': method, 'code': code}), account);
  }

  Future<SignInResult> _certificate(String? account) async =>
      _result(await widget.client.submit({'method': 'certificate', if (account != null && account.isNotEmpty) 'user': account}), account);

  Future<SignInResult> _passkey(String? account, PasskeyAuthenticator authenticator) async {
    final asked = await widget.client.passkeyChallenge();
    final refused = asked.refused;
    if (refused != null) return _result(refused, account);
    final options = asked.options!;
    final assertion = await authenticator.get(
      PasskeyRequest(
        challenge: options.challenge,
        // A desktop app has no page to take its site from: the relying party is what the portal named, else the portal's own host,
        // and the origin is the portal's own, the one its provider is set to accept.
        rpId: options.rpId ?? widget.client.base.host,
        origin: widget.client.base.origin,
        allowCredentials: options.allow,
        userVerification: options.verification,
        timeout: options.timeout,
      ),
    );
    final answer = passkeyAnswer(
      id: assertion.id,
      rawId: assertion.rawId,
      authenticatorData: assertion.authenticatorData,
      clientDataJson: assertion.clientDataJson,
      signature: assertion.signature,
      userHandle: assertion.userHandle,
    );
    return _result(await widget.client.submit({'method': 'passkey', 'answer': answer}), account);
  }

  void _signedIn() {
    if (_offer && !_offering) {
      setState(() => _offering = true);
      return;
    }
    _goOn();
  }

  void _enrol() => unawaited(Future<void>.sync(() => (widget.openPage ?? navigateTo)(widget.client.base.resolve('portal/certificate'))));

  void _goOn() {
    final to = _handoff;
    if (to != null) {
      widget.onHandoff(to);
    } else {
      widget.onSignedIn();
    }
  }

  void _startAgain() => unawaited(widget.client.cancel());

  @override
  Widget build(BuildContext context) {
    if (_offering) {
      return _Offer(
        text: context.t('portal_signin.certificate_offer'),
        enrol: context.t('portal_signin.certificate_enrol'),
        skip: context.t('portal_signin.certificate_skip'),
        onEnrol: _enrol,
        onSkip: _goOn,
      );
    }
    final state = _state;
    if (_failure != null || state is PortalUnavailable) {
      return _Message(
        text: portalReasonText(context, state is PortalUnavailable ? state.reason : 'unavailable'),
        retry: context.t('portal_signin.retry'),
        onRetry: () => unawaited(_load()),
      );
    }
    if (state is! PortalNoSession) return const Scaffold(body: Center(child: CircularProgressIndicator()));
    final methods = _methods(state.methods);
    if (methods.isEmpty) {
      return _Message(text: context.t('portal_signin.none'), retry: context.t('portal_signin.retry'), onRetry: () => unawaited(_load()));
    }
    return SignInScreen(
      methods: methods,
      step: state.next ? const SignInStep.next(account: '') : const SignInStep.first(),
      notice: _notice ?? (state.next ? _setupNotice(state.setup) : null),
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
      strings: portalSignInStrings(context),
      passkeys: widget.passkeys,
      // Every method has its callback: the screen offers the ones `methods` names, and a next step may name others.
      callbacks: SignInCallbacks(
        password: _password,
        totp: (account, code) => _code('totp', account, code),
        recoveryCode: (account, code) => _code('recovery_code', account, code),
        certificate: _certificate,
        passkey: _passkey,
        startAgain: _startAgain,
      ),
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

class _Message extends StatelessWidget {
  const _Message({required this.text, required this.retry, required this.onRetry});

  final String text;
  final String retry;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) => Scaffold(
    body: Center(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Semantics(liveRegion: true, child: Text(text)),
          const SizedBox(height: 16),
          FilledButton(onPressed: onRetry, child: Text(retry)),
        ],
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
    theme: themeFor(LookId.canoa, Brightness.light),
    darkTheme: themeFor(LookId.canoa, Brightness.dark),
    themeMode: ThemeMode.system,
    builder: (context, child) => AppTextHost(language: null, child: child ?? const SizedBox.shrink()),
    home: PortalSignInPage(client: client, onSignedIn: onSignedIn, onHandoff: onHandoff, passkeys: passkeys, openPage: openPage),
  );
}
