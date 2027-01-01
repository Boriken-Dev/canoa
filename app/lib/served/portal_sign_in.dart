import 'dart:async';
import 'dart:convert';

import 'package:caney/sign_in.dart' show SignInOffer, SignInSetup;
import 'package:http/http.dart' as http;

/// The words the portal's `Portal-Refusal` header takes (`docs/portal.md`, "What the app reads of an answer"). An id the app does not
/// know reads as [unknownReason].
const portalReasons = <String>{
  'credentials',
  'certificate-refused',
  'certificate-absent',
  'certificate-unreadable',
  'certificate-expired',
  'certificate-unpinned',
  'certificate-no-account',
  'certificate-several-accounts',
  'certificate-account-differs',
  'code-wrong',
  'passkey-refused',
  'sign-in-ended',
  'too-many-attempts',
  'busy',
  'unavailable',
  'method-not-offered',
  'origin',
};

/// What the app says for a refusal whose reason is none of [portalReasons], or that carried none.
const unknownReason = 'unknown';

/// Where a browser is in signing in to a portal.
sealed class PortalState {
  const PortalState();
}

/// A session holds: the app can start as the person.
final class PortalHasSession extends PortalState {
  const PortalHasSession();
}

/// Nobody is signed in. [offer] is what the portal offers now: the ways in in its order, whether a first step has passed and these
/// are the ones that can finish the sign-in, how long that step lasts, whether a code may be set up, and whether the request carried a
/// certificate.
final class PortalNoSession extends PortalState {
  const PortalNoSession(this.offer);
  final SignInOffer offer;
}

/// The portal cannot say, or said it is not available.
final class PortalUnavailable extends PortalState {
  const PortalUnavailable(this.reason);
  final String reason;
}

/// What a form posted to `POST /portal/login` came to.
sealed class PortalOutcome {
  const PortalOutcome();
}

/// The session is open.
/// [offerCertificate] says the portal offers to pin the certificate the browser presented (`Portal-Offer: certificate`).
final class PortalIn extends PortalOutcome {
  const PortalIn({this.offerCertificate = false});
  final bool offerCertificate;
}

/// A step passed and another is wanted, as [offer] says.
final class PortalNeedsStep extends PortalOutcome {
  const PortalNeedsStep(this.offer);
  final SignInOffer offer;
}

/// Refused; [reason] is one of [portalReasons] or [unknownReason], [status] the answer's, [certificate] the subject of the
/// certificate the browser sent, when the portal named it.
final class PortalRefused extends PortalOutcome {
  const PortalRefused(this.reason, this.status, {this.certificate});
  final String reason;
  final int status;
  final String? certificate;
}

/// Too many tries: wait [seconds], for [reason].
final class PortalMustWait extends PortalOutcome {
  const PortalMustWait(this.seconds, this.reason);
  final int seconds;
  final String reason;
}

/// An Office dialog's sign-in is done: the page goes to [to], which carries the string the task pane claims.
final class PortalHandoff extends PortalOutcome {
  const PortalHandoff(this.to);
  final String to;
}

/// What the portal asked for a passkey: WebAuthn's request options, as the portal made them (`{"options": {"publicKey": {...}}}`).
final class PortalPasskeyOptions {
  const PortalPasskeyOptions({required this.challenge, this.rpId, this.allow = const [], this.verification = 'preferred', this.timeout});

  final String challenge;
  final String? rpId;
  final List<String> allow;
  final String verification;
  final Duration? timeout;
}

/// The portal's sign-in as the app drives it: the same form the old page posted, the status codes, `Retry-After` and the portal's
/// `Canoa-*` headers. The cookies are the browser's own (the page cannot read them) or the HTTP client's.
final class PortalSignInClient {
  PortalSignInClient({required this.base, http.Client? client}) : _client = client ?? http.Client(), _ownClient = client == null;

  /// The portal's own address; its paths are relative to this (the page's base, `/` or a prefix such as `/canoa/`).
  final Uri base;

  final http.Client _client;
  final bool _ownClient;

  Uri _at(String path) => base.resolve(path);

  /// Whether a session holds, else the ways in the portal offers now.
  Future<PortalState> state() async {
    final session = await _client.get(_at('portal/session'));
    if (session.statusCode == 200) return const PortalHasSession();
    if (session.statusCode != 401) return PortalUnavailable(_reason(session));
    final methods = await _client.get(_at('portal/methods'));
    if (methods.statusCode != 200) return PortalUnavailable(_reason(methods));
    final offer = _offer(methods.body);
    if (offer == null) return const PortalUnavailable(unknownReason);
    return PortalNoSession(offer);
  }

  /// Where a browser of this computer may go on with the sign-in that waits for a code (to set one up): the page's address with a
  /// string that is good once, from `POST /portal/handoff`, since the cookie of a pending sign-in is no other browser's. Null when
  /// the portal gave none.
  Future<Uri?> handoff() async {
    final response = await _client.post(_at('portal/handoff'));
    final to = response.headers['portal-handoff'];
    return response.statusCode == 200 && to != null ? base.resolve(to) : null;
  }

  /// Posts a sign-in step as a form and says what it came to.
  Future<PortalOutcome> submit(Map<String, String> form) async {
    final response = await _client.post(_at('portal/login'), body: form);
    final handoff = response.headers['portal-handoff'];
    if (response.statusCode == 200 && handoff != null) return PortalHandoff(handoff);
    if (response.statusCode == 429) {
      final wait = int.tryParse(response.headers['retry-after'] ?? '') ?? 60;
      return PortalMustWait(wait, _reason(response));
    }
    if (response.statusCode >= 400) return PortalRefused(_reason(response), response.statusCode, certificate: _certificate(response));
    if (response.statusCode == 200 && response.headers['portal-offer'] == 'certificate') return const PortalIn(offerCertificate: true);
    // A redirect is followed by the browser, so the answer is read from where it ended: a session, or the next step.
    final now = await state();
    return switch (now) {
      PortalHasSession() => const PortalIn(),
      PortalNoSession(:final offer) when offer.next => PortalNeedsStep(offer),
      PortalNoSession() => const PortalRefused('sign-in-ended', 401),
      PortalUnavailable(:final reason) => PortalRefused(reason, 503),
    };
  }

  /// `method=cancel`: ends the pending sign-in, so the first step is asked again.
  Future<void> cancel() async {
    await _client.post(_at('portal/login'), body: {'method': 'cancel'});
  }

  /// A challenge for the passkey step the browser is at (`POST /portal/passkey`); a refusal is [PortalRefused] or [PortalMustWait].
  Future<({PortalPasskeyOptions? options, PortalOutcome? refused})> passkeyChallenge() async {
    final response = await _client.post(_at('portal/passkey'));
    if (response.statusCode == 429) {
      final wait = int.tryParse(response.headers['retry-after'] ?? '') ?? 30;
      return (options: null, refused: PortalMustWait(wait, _reason(response)));
    }
    if (response.statusCode != 200) return (options: null, refused: PortalRefused(_reason(response), response.statusCode));
    final options = _passkeyOptions(response.body);
    if (options == null) return (options: null, refused: const PortalRefused(unknownReason, 503));
    return (options: options, refused: null);
  }

  void close() {
    if (_ownClient) _client.close();
  }

  static String? _certificate(http.Response response) {
    final said = response.headers['portal-certificate'];
    if (said == null || said.isEmpty) return null;
    try {
      return Uri.decodeComponent(said);
    } on Object {
      return null;
    }
  }

  static String _reason(http.Response response) {
    final said = response.headers['portal-refusal'];
    return said != null && portalReasons.contains(said) ? said : unknownReason;
  }

  // `{"methods": [...], "next": bool, "ends_in_s": 300, "setup": "allowed", "certificate": true}`, the portal's own answer.
  static SignInOffer? _offer(String body) {
    try {
      final decoded = jsonDecode(body);
      if (decoded is! Map<String, Object?>) return null;
      final methods = decoded['methods'];
      if (methods is! List<Object?>) return null;
      final next = decoded['next'] == true;
      final ends = decoded['ends_in_s'];
      final certificate = decoded['certificate'];
      return SignInOffer(
        methods: [for (final each in methods) if (each is String) each],
        next: next,
        endsIn: next && ends is int && ends > 0 ? Duration(seconds: ends) : null,
        setup: switch (decoded['setup']) {
          'allowed' => SignInSetup.allowed,
          'administrator' => SignInSetup.administrator,
          _ => null,
        },
        certificate: certificate is bool ? certificate : null,
      );
    } on FormatException {
      return null;
    }
  }

  // `{"options": {"publicKey": {"challenge", "rpId", "allowCredentials": [{"id"}], "userVerification", "timeout"}}}`: WebAuthn's own
  // request options, which the browser's `navigator.credentials.get` takes as they are.
  static PortalPasskeyOptions? _passkeyOptions(String body) {
    try {
      final decoded = jsonDecode(body);
      final options = decoded is Map<String, Object?> ? decoded['options'] : null;
      final key = options is Map<String, Object?> ? options['publicKey'] : null;
      if (key is! Map<String, Object?>) return null;
      final challenge = key['challenge'];
      if (challenge is! String) return null;
      final allowed = key['allowCredentials'];
      final timeout = key['timeout'];
      return PortalPasskeyOptions(
        challenge: challenge,
        rpId: key['rpId'] is String ? key['rpId']! as String : null,
        allow: [
          if (allowed is List<Object?>)
            for (final each in allowed)
              if (each is Map<String, Object?> && each['id'] is String) each['id']! as String,
        ],
        verification: key['userVerification'] is String ? key['userVerification']! as String : 'preferred',
        timeout: timeout is int ? Duration(milliseconds: timeout) : null,
      );
    } on FormatException {
      return null;
    }
  }
}

/// The answer a passkey made, in the shape WebAuthn's JSON gives a `PublicKeyCredential`, which the portal's provider checks.
String passkeyAnswer({
  required String id,
  required String rawId,
  required String authenticatorData,
  required String clientDataJson,
  required String signature,
  String? userHandle,
}) => jsonEncode({
  'id': id,
  'rawId': rawId,
  'type': 'public-key',
  'response': {
    'authenticatorData': authenticatorData,
    'clientDataJSON': clientDataJson,
    'signature': signature,
    'userHandle': userHandle,
  },
  'clientExtensionResults': const <String, Object?>{},
});
