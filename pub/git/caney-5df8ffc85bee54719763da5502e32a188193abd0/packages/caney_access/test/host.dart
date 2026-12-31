// A stand-in for a host built on coqui-access, and for the person's device: what each call answers is the test's.
import 'dart:async';

import 'package:caney/sign_in.dart';
import 'package:caney_access/caney_access.dart';

final address = Uri.parse('https://host.example:8443/app/?page=1#/in');

Map<String, Object?> done([Object? data]) => {'kind': 'done', 'data': ?data};

Map<String, Object?> more(
  List<String> methods, {
  bool next = false,
  int? endsInS,
  String? setup,
  bool? certificate,
  String? token,
}) => {
  'kind': 'more',
  'methods': methods,
  'next': next,
  'ends_in_s': ?endsInS,
  'setup': ?setup,
  'certificate': ?certificate,
  'token': ?token,
};

Map<String, Object?> refused(
  String reason, {
  bool ended = false,
  int? againInS,
}) => {
  'kind': 'refused',
  'reason': reason,
  'ended': ended,
  'again_in_s': ?againInS,
};

/// WebAuthn's request options as a host sends them: JSON text.
const options =
    '{"publicKey":{"challenge":"AAAA","rpId":"host.example","timeout":60000,'
    '"allowCredentials":[{"type":"public-key","id":"BBBB"}],"userVerification":"required"}}';

Map<String, Object?> challenge({String text = options, String? handle}) => {
  'options': text,
  'handle': ?handle,
};

final class Host {
  final requests = <SignInRequest>[];

  /// What a call answers, by its name; it may answer later, or throw.
  final on = <String, FutureOr<Object?> Function()>{};

  Future<Object?> send(SignInRequest request, [Future<void>? givenUp]) async {
    requests.add(request);
    final answer = on[request.call];
    if (answer == null) throw StateError('nothing answers ${request.call}');
    return answer();
  }

  List<String> get calls => [for (final request in requests) request.call];

  Map<String, Object?> get last => requests.last.body;
}

final class Device implements PasskeyAuthenticator {
  @override
  bool available = true;

  final requests = <PasskeyRequest>[];

  /// What [get] does before it signs; it may wait, or throw.
  FutureOr<void> Function()? before;

  @override
  Future<PasskeyAssertion> get(PasskeyRequest request) async {
    requests.add(request);
    await before?.call();
    return const PasskeyAssertion(
      id: 'id',
      rawId: 'raw',
      authenticatorData: 'auth',
      clientDataJson: 'client',
      signature: 'sig',
    );
  }
}

/// What was kept for `done`, over [host].
final class Kept {
  Kept(
    Host host, {
    Set<SignInMethodKind>? kinds,
    String? passwordLabel,
    String? passwordTab,
  }) {
    backend = AccessSignIn(
      address: address,
      send: host.send,
      onDone: (data) async {
        await before?.call();
        kept.add(data);
      },
      kinds: kinds,
      passwordLabel: passwordLabel,
      passwordTab: passwordTab,
    );
  }

  late final AccessSignIn backend;

  /// The data of each `done`, in order.
  final kept = <Object?>[];

  /// What keeping does first; it may wait, or throw.
  FutureOr<void> Function()? before;
}

/// A host that keeps the session in a cookie, behind a browser's requests. A password is answered when the test says so.
final class CookieHost {
  CookieHost({this.aborts = false});

  /// The app's send heeds [send]'s `givenUp`: the request ends at once and its cookie is never set.
  final bool aborts;

  /// Who the browser's session cookie says is signed in.
  String? cookie;

  final requests = <SignInRequest>[];

  /// Completes the password of a name.
  final answers = <String, Completer<void>>{};

  /// The `givenUp` of each request, by its call: true once it has completed.
  final given = <String, bool>{};

  bool startAgainFails = false;

  /// What the first question is answered, whatever the cookie says.
  Object? offerReply;

  /// What `start_again` is answered, with nothing ended.
  Object? startAgainReply;

  List<String> get calls => [for (final request in requests) request.call];

  Future<Object?> send(SignInRequest request, [Future<void>? givenUp]) async {
    requests.add(request);
    given[request.call] = false;
    unawaited(givenUp?.then((_) => given[request.call] = true));
    switch (request.call) {
      case SignInCall.offer:
        if (offerReply case final reply?) return reply;
        return cookie == null ? more(['password']) : done(cookie);
      case SignInCall.startAgain:
        if (startAgainFails) throw StateError('no network');
        if (startAgainReply case final reply?) return reply;
        cookie = null;
        return null;
      case SignInCall.password:
        final name = request.body['name']! as String;
        final answer = answers[name] = Completer<void>();
        if (aborts) {
          final aborted = await Future.any([
            answer.future.then((_) => false),
            givenUp!.then((_) => true),
          ]);
          if (aborted) throw StateError('aborted');
        } else {
          await answer.future;
        }
        cookie = name;
        return done(name);
      case SignInCall.code:
        return more(['totp'], next: true, token: 'waiting');
      default:
        throw StateError('nothing answers ${request.call}');
    }
  }
}
