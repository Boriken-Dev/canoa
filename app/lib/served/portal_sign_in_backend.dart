import 'package:caney/sign_in.dart';

import 'portal_sign_in.dart';

/// The portal answered with nothing the app can read as an offer or a refusal: caney's flow says that it cannot reach the server.
final class PortalNotUnderstood implements Exception {
  const PortalNotUnderstood();

  @override
  String toString() => 'The portal answered with nothing the app can read.';
}

/// What caney's `SignInFlow` asks of the portal, over [PortalSignInClient]: the form `POST /portal/login` takes, its status codes,
/// `Retry-After` and `Portal-Refusal`, read as caney's answers and reasons.
///
/// The ends of a sign-in the flow cannot carry are left here for the page to read once it says it is signed in: [handoff], the
/// address an Office dialog goes to, and [offersCertificate], the portal's offer to pin the certificate the browser presented.
final class PortalSignInBackend extends SignInBackend {
  PortalSignInBackend(this.client);

  final PortalSignInClient client;

  /// Where an Office dialog goes next, when the sign-in just done was made for one.
  String? get handoff => _handoff;

  /// Whether the portal offers to pin the certificate the browser presented, after a password sign-in.
  bool get offersCertificate => _offersCertificate;

  /// The subject of the certificate the last try was refused with, when the portal named it.
  String? get certificateSubject => _certificateSubject;

  /// The reason of the certificate refusal that ended the sign-in, when one did.
  String? get endedBy => _endedBy;

  String? _certificateSubject;
  String? _endedBy;
  String? _handoff;
  bool _offersCertificate = false;

  /// A step has passed and the sign-in waits for the next.
  bool _waiting = false;

  /// The account the password step named: a later password or certificate step is checked for it.
  String? _account;

  /// The reason the app words for the portal's [refusal]: caney's shared words where they say it, Canoa's own where the portal
  /// has more to say (`certificate_absent`, `certificate_unreadable`, `certificate_no_account`, `certificate_several_accounts`,
  /// `certificate_account_differs`, `busy`, `origin`), and `unknown` for a word the app lacks.
  static String reasonOf(String refusal) => switch (refusal) {
    'credentials' || 'certificate-refused' || 'code-wrong' || 'passkey-refused' => 'failed',
    'certificate-absent' => 'certificate_absent',
    'certificate-unreadable' => 'certificate_unreadable',
    'certificate-expired' => 'certificate_expired',
    'certificate-unpinned' => 'certificate_not_enrolled',
    'certificate-no-account' => 'certificate_no_account',
    'certificate-several-accounts' => 'certificate_several_accounts',
    'certificate-account-differs' => 'certificate_account_differs',
    'sign-in-ended' => 'ended',
    'too-many-attempts' => 'too_many_attempts',
    'busy' => 'busy',
    'unavailable' => 'unavailable',
    'method-not-offered' => 'not_offered',
    'origin' => 'origin',
    _ => 'unknown',
  };

  @override
  Future<SignInOffer?> offer() async {
    _handoff = null;
    _offersCertificate = false;
    _certificateSubject = null;
    _endedBy = null;
    final state = await client.state();
    switch (state) {
      case PortalHasSession():
        return null;
      case PortalUnavailable(:final reason):
        // The portal said why (busy, not available): its words, with the retry button.
        throw reason == unknownReason ? const PortalNotUnderstood() : SignInDenied(reasonOf(reason));
      case PortalNoSession(:final offer):
        _waiting = offer.next;
        if (!offer.next) _account = null;
        return offer;
    }
  }

  @override
  Future<SignInAnswer> password(String account, String password) {
    if (account.isNotEmpty) _account = account;
    return _post({'method': 'password', 'password': password, 'user': ?_account});
  }

  // A code names no account: the portal knows whose it is from the sign-in that waits.
  @override
  Future<SignInAnswer> code(String code, {required bool recovery}) => _post({'method': recovery ? 'recovery_code' : 'totp', 'code': code});

  @override
  Future<SignInAnswer> certificate() => _post({'method': 'certificate', if (_waiting && _account != null) 'user': _account!});

  @override
  Future<SignInAnswer> passkey(PasskeyAuthenticator authenticator) async {
    _certificateSubject = null;
    _endedBy = null;
    final ({PortalPasskeyOptions? options, PortalOutcome? refused}) asked;
    try {
      asked = await client.passkeyChallenge();
    } on Object {
      return const SignInDenied('unreachable');
    }
    final refused = asked.refused;
    if (refused != null) return _answer(refused);
    final options = asked.options!;
    // The device's own prompt may be left (`PasskeyCancelled`), refuse the site or fail: the screen words each.
    final assertion = await authenticator.get(
      PasskeyRequest(
        challenge: options.challenge,
        rpId: options.rpId,
        // The portal's own address, the one its provider is set to accept: the relying party has to be its site.
        origin: client.base.origin,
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
    return _post({'method': 'passkey', 'answer': answer});
  }

  @override
  Future<void> startAgain() async {
    _account = null;
    _waiting = false;
    await client.cancel();
  }

  Future<SignInAnswer> _post(Map<String, String> form) async {
    try {
      return await _answer(await client.submit(form));
    } on Object {
      _certificateSubject = null;
      _endedBy = null;
      // The portal did not answer: not a refusal, so the person is told to try again and keeps the step and what was typed.
      return const SignInDenied('unreachable');
    }
  }

  Future<SignInAnswer> _answer(PortalOutcome outcome) async {
    _certificateSubject = outcome is PortalRefused ? outcome.certificate : null;
    _endedBy = null;
    switch (outcome) {
      case PortalIn(:final offerCertificate):
        _offersCertificate = offerCertificate;
        return const SignInDone();
      case PortalHandoff(:final to):
        _handoff = to;
        return const SignInDone();
      case PortalNeedsStep(:final offer):
        _waiting = true;
        return SignInMore(offer);
      case PortalMustWait(:final seconds, :final reason):
        return SignInHeld(seconds, reason: reasonOf(reason));
      case PortalRefused(:final reason):
        final word = reasonOf(reason);
        // A refusal at a step the person was between may have used the last of its tries: the sign-in is gone, and the portal says
        // so only to the next try, so ask now and start over at once.
        if (_waiting && (word == 'failed' || word.startsWith('certificate_')) && await _gone()) {
          if (word.startsWith('certificate_') || _certificateSubject != null) _endedBy = word;
          return const SignInDenied('ended');
        }
        return SignInDenied(word);
    }
  }

  Future<bool> _gone() async {
    try {
      final state = await client.state();
      return state is PortalNoSession && !state.offer.next;
    } on Object {
      return false;
    }
  }
}
