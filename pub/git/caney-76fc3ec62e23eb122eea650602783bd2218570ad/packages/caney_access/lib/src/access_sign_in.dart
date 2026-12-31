import 'dart:async';
import 'dart:convert';

import 'package:caney/sign_in.dart';
import 'package:coqui_access/sign_in.dart';
import 'package:flutter/foundation.dart';

const _unreachable = SignInDenied('unreachable');
const _unreadable = SignInDenied('unreadable');

/// What an answer nobody waits for is: of a sign-in that is gone.
const _gone = SignInDenied('ended');

/// The calls that sign nobody in: giving one up leaves nothing to end at the host.
const _signsNobodyIn = {
  SignInCall.offer,
  SignInCall.passkeyChallenge,
  SignInCall.startAgain,
};

/// How long a certificate is waited for at least: a browser asks the person which one, and for its PIN, while the request is out.
const _certificateLimit = Duration(minutes: 5);

/// The key, in the zone of a request, of the [AccessSignIn] whose call it is.
final _ours = Object();

/// A reply nobody waits for. Thrown out of the sender, so the client reads nothing of it and its token stays as it is.
class _Late implements Exception {
  const _Late();
}

/// The host refused `start_again`: it has not ended anything, which reads as no reply.
class _NotEnded implements Exception {
  const _NotEnded();
}

/// A request of a flow's call that is out.
class _Request {
  _Request({required this.signs});

  /// The call can sign somebody in.
  final bool signs;
  final givenUp = Completer<void>();

  /// Completes when nothing waits for the request any more: it ended, or took too long.
  final over = Completer<void>();

  void giveUp() {
    if (!givenUp.isCompleted) givenUp.complete();
  }
}

/// Sends one request to the host, as coqui_access's [SignInSend] does. [givenUp] completes when nobody waits for the reply
/// any more: abort the request then, so that what the host would answer cannot reach the person's browser.
///
/// A [SignInDenied] or [SignInHeld] thrown or answered here is a refusal of the app's own, and the call's answer. An
/// [AccessAppDone] answered here is a sign-in the app made itself.
typedef AccessSend = Future<Object?> Function(
  SignInRequest request,
  Future<void> givenUp,
);

/// A sign-in the app made itself, which [AccessSend] answers in place of a reply (a key it checked, say). It set no session
/// in the browser, so a `start_again` that is owed stays owed.
final class AccessAppDone {
  const AccessAppDone([this.data]);

  /// What `onDone` gets, as the data of a host's `done`.
  final Object? data;
}

/// caney's sign-in flow over a host built on coqui-access. The app sends the requests and keeps the session.
///
/// Every reply becomes caney's own answer: `done` once [onDone] has kept what came with it, `more` the next offer, `refused` a
/// [SignInDenied], or a [SignInHeld] where the host says how long to wait. A request with no reply is `unreachable`, a reply
/// that cannot be read `unreadable`: in both the waiting sign-in's token is kept and the same step can be tried again. One that
/// took too long is ended at the host too, and the next step begins again from the first. A [SignInDenied] or [SignInHeld]
/// that `send` throws or answers is the answer as it is, with `ended: true` where it ends a sign-in that waits.
///
/// A `done` is the end of the sign-in: while [onDone] runs nothing is offered or tried.
///
/// The host is owed a `start_again` when a call that can sign in is given up or takes too long, when what one signed in is not
/// kept, when `send` refuses a step, when a first question follows a step with no reply of the host's to read, and when the
/// person starts again. Nothing else is asked until one got through: one the host answers `refused` did not.
///
/// One object is one host's sign-in, one at a time: keep it for as long as a flow shows, since a new one begins the flow
/// again.
class AccessSignIn extends SignInBackend {
  /// [address] is the server's, as the app knows it: an `http` or `https` address, of which a passkey is asked for the scheme,
  /// host and port ([PasskeyRequest.originOf], an [ArgumentError] for an address that states none). [send] sends one request
  /// to the host and answers the decoded reply.
  ///
  /// [onDone] gets what the host sent with `done` (null when nothing), and is awaited before the flow hears of it. What it
  /// throws is not passed on: a step then throws a [StateError] and [offer] a [SignInDenied] `failed`, and nobody is signed in.
  ///
  /// [timeLimit] is how long a request of the flow is waited for: then it is given up, as no reply. A certificate's is waited
  /// for five minutes at least, since a person picks it meanwhile.
  AccessSignIn({
    required Uri address,
    required this._send,
    required this._onDone,
    this._kinds,
    this._passwordLabel,
    this._passwordTab,
    this._timeLimit = const Duration(seconds: 30),
  }) : _origin = PasskeyRequest.originOf(address);

  final String _origin;
  final AccessSend _send;
  final FutureOr<void> Function(Object? data) _onDone;
  final Set<SignInMethodKind>? _kinds;
  final String? _passwordLabel;
  final String? _passwordTab;
  final Duration _timeLimit;

  /// The client every call goes through, for a step of the app's own. Its answers are coqui_access's and [onDone] is not
  /// called for them; its requests are not timed, waited for or given up.
  late final SignInClient client = SignInClient(send: _sendOne);

  /// Goes up when the calls that are out are given up.
  int _turn = 0;

  final _out = <_Request>{};

  /// The `onDone` under way: true when it kept. Null when none runs.
  Future<bool>? _keeping;

  /// The browser may hold a session nobody waits for: the host is to be told `start_again`.
  bool _owed = false;

  /// The waiting sign-in's token, as last sent or read: the client drops its own before it sends `start_again`, and at a
  /// sign-in of the app's own.
  String? _token;

  /// A sign-in waits at the host for its next step.
  bool _waiting = false;

  /// A step had no reply, or one that cannot be read: the browser may hold its session all the same.
  bool _unsure = false;

  /// The telling under way.
  Future<void>? _paying;

  /// A sign-in was kept here, and the host has not said since that nobody is signed in: its session is not ended.
  bool _held = false;

  /// What the app named in `kinds`, else every kind but [SignInMethodKind.negotiate]: `coqui_access` has no call for a
  /// ticket, so an app that does one overrides [negotiate] and names it.
  @override
  Set<SignInMethodKind> get kinds =>
      _kinds ??
      (SignInMethodKind.values.toSet()..remove(SignInMethodKind.negotiate));

  @override
  Future<SignInOffer?> offer() async {
    if (_unsure) _owe();
    final turn = _turn;
    SignInReply reply;
    try {
      // A `done` is not believed while an end is owed: it may be of the sign-in that is to be ended.
      do {
        if (await _wait()) return null;
        if (turn != _turn) throw _gone;
        reply = await _ask((client) => client.offer());
      } while (reply is SignInReplyDone && (_owed || _paying != null));
    } on Object catch (error) {
      if (turn != _turn) throw _gone;
      final answer = _noAnswer(SignInCall.offer, error);
      if (identical(answer, _unreadable)) throw answer;
      rethrow;
    }
    if (turn != _turn) throw _gone;
    switch (reply) {
      case SignInReplyDone(:final data):
        if (!await _keep(data)) throw const SignInDenied('failed');
        return null;
      case SignInReplyMore():
        return _offerOf(reply);
      case SignInReplyRefused():
        throw _refusal(reply);
    }
  }

  /// An empty [account] is the password of the sign-in that waits: no name is sent.
  @override
  Future<SignInAnswer> password(String account, String password) => _step(
    SignInCall.password,
    (client) => client.password(account.isEmpty ? null : account, password),
  );

  @override
  Future<SignInAnswer> code(String code, {required bool recovery}) => recovery
      ? _step(SignInCall.recoveryCode, (client) => client.recoveryCode(code))
      : _step(SignInCall.code, (client) => client.code(code));

  @override
  Future<SignInAnswer> certificate() =>
      _step(SignInCall.certificate, (client) => client.certificate());

  @override
  Future<SignInAnswer> accessKey(String key) =>
      _step(SignInCall.accessKey, (client) => client.accessKey(key));

  @override
  Future<SignInAnswer> account(String account) =>
      _step(SignInCall.account, (client) => client.account(account));

  @override
  Future<SignInAnswer> proxy() =>
      _step(SignInCall.proxy, (client) => client.proxy());

  /// What [authenticator] throws passes through, for the screen to say: [PasskeyCancelled], [PasskeySiteRefused] (the host
  /// asks for a passkey of another site than [address], or [address] can have none), or a failure of the device.
  @override
  Future<SignInAnswer> passkey(PasskeyAuthenticator authenticator) async {
    final turn = _turn;
    final SignInPasskeyReply first;
    try {
      if (await _wait() || turn != _turn) return _gone;
      first = await _ask((client) => client.passkeyChallenge());
      if (first case SignInReplyDone(data: AccessAppDone())) {
        if (await _endFirst()) return _gone;
      }
    } on Object catch (error) {
      return turn != _turn
          ? _gone
          : _noAnswer(SignInCall.passkeyChallenge, error);
    }
    if (turn != _turn) return _gone;
    switch (first) {
      case SignInReply():
        return _answer(first);
      case SignInChallenge(:final options, :final handle):
        final request = _requestOf(options);
        if (request == null) return _unreadable;
        final assertion = await authenticator.get(request);
        // Not sent for a sign-in nobody waits for: the host would sign this person in.
        if (turn != _turn) return _gone;
        return _step(
          SignInCall.passkey,
          (client) =>
              client.passkey(jsonEncode(assertion.toJson()), handle: handle),
        );
    }
  }

  /// The session of a sign-in that was kept is left alone.
  @override
  Future<void> startAgain() async {
    abandon();
    final keeping = _keeping;
    if (keeping != null && await keeping) return;
    if (!_held) _owed = true;
    if (_owed || _paying != null) await _pay();
  }

  @override
  void abandon() {
    _turn++;
    for (final request in _out) {
      request.giveUp();
    }
    if (_out.any((request) => request.signs)) _owe();
  }

  void _owe() {
    _unsure = false;
    _held = false;
    _waiting = false;
    _owed = true;
    // What stops it is told where it is sent, and the end stays owed.
    _pay().ignore();
  }

  Future<void> _pay() => _paying ??= _end().whenComplete(() => _paying = null);

  /// Tells the host `start_again` once no request is out, so that no reply can follow it. Throws what telling it threw.
  Future<void> _end() async {
    while (_owed) {
      while (_out.isNotEmpty) {
        await Future.wait([for (final request in _out) request.over.future]);
      }
      // A sign-in that came meanwhile has taken the place of the one to end.
      if (!_owed) return;
      _owed = false;
      try {
        await _ask((client) => client.startAgain());
      } on Object catch (error) {
        _owed = true;
        _tell(SignInCall.startAgain, 'no reply (${error.runtimeType})');
        rethrow;
      }
    }
  }

  /// What a call waits for before it asks: true when somebody has been signed in meanwhile. Throws when an end that is owed
  /// does not get through.
  Future<bool> _wait() async {
    final keeping = _keeping;
    if (keeping != null && await keeping) return true;
    if (_owed || _paying != null) await _pay();
    return false;
  }

  /// [call] made as the flow's: timed, given up with the others, and its reply read only while it is waited for.
  Future<T> _ask<T>(Future<T> Function(SignInClient client) call) =>
      runZoned(() => call(client), zoneValues: {_ours: this});

  /// What `send` answers to [sent]: a refusal it answers is thrown, as one it throws.
  Future<Object?> _answered(SignInRequest sent, Future<void> givenUp) async {
    final reply = await _send(sent, givenUp);
    switch (reply) {
      case final SignInDenied refusal:
        throw refusal;
      case final SignInHeld wait:
        throw wait;
      default:
        return reply;
    }
  }

  Future<Object?> _sendOne(SignInRequest sent) async {
    if (Zone.current[_ours] != this) {
      final reply = await _answered(sent, Completer<void>().future);
      return reply is AccessAppDone
          ? {'kind': 'done', 'data': reply.data}
          : reply;
    }
    final request = _Request(signs: !_signsNobodyIn.contains(sent.call));
    if (sent.body['token'] case final String token) _token = token;
    final named = sent.call == SignInCall.startAgain && _token != null
        ? SignInRequest(sent.call, {...sent.body, 'token': _token})
        : sent;
    final reply = _answered(named, request.givenUp.future);
    // What comes after all may leave the browser holding a session: a done, or a reply the app then refused.
    void came(bool mayHaveSet) {
      if (mayHaveSet && request.signs && request.givenUp.isCompleted) _owe();
    }

    reply
        .then(
          (data) => came(data is Map && data['kind'] == 'done'),
          onError: (Object error) =>
              came(error is SignInDenied || error is SignInHeld),
        )
        .ignore();
    final limit =
        sent.call == SignInCall.certificate && _timeLimit < _certificateLimit
        ? _certificateLimit
        : _timeLimit;
    // The end of a sign-in is not given up with the calls: it is owed until it gets through.
    if (sent.call != SignInCall.startAgain) _out.add(request);
    try {
      final data = await reply.timeout(
        limit,
        onTimeout: () {
          request.giveUp();
          if (request.signs) _owe();
          throw TimeoutException(null, limit);
        },
      );
      if (request.givenUp.isCompleted) throw const _Late();
      if (data case {'kind': 'refused'}
          when sent.call == SignInCall.startAgain) {
        throw const _NotEnded();
      }
      // A new token is the sign-in that waits from here; a `done`, a first step offered or an end leaves none.
      if (data case {'kind': 'done' || 'more'}) {
        if (data case {'token': final String token}) {
          _token = token;
        } else if (data case {'kind': 'done'}) {
          _token = null;
        } else if (data case {'next': != true}) {
          _token = null;
        }
      }
      if (data case {'kind': 'more'}) _waiting = data['next'] == true;
      if (data case {'kind': 'done'}) _waiting = false;
      if (sent.call == SignInCall.startAgain) {
        _token = null;
        _waiting = false;
      }
      // A host's session takes the place of any the browser held.
      if (data case {'kind': 'done'} when request.signs) {
        _owed = _unsure = false;
      }
      if (data case {'kind': 'more'}) _held = false;
      // The marker stays on the data: the step looks for it, and onDone gets what is in it.
      return data is AccessAppDone ? {'kind': 'done', 'data': data} : data;
    } finally {
      _out.remove(request);
      request.over.complete();
    }
  }

  /// Hands [data] to `onDone`. False when that threw.
  Future<bool> _keep(Object? data) => _keeping = () async {
    try {
      await Future.sync(
        () => _onDone(data is AccessAppDone ? data.data : data),
      );
      return _held = true;
    } on Object {
      // Its error may hold the data, so it goes no further.
      return false;
    } finally {
      _keeping = null;
    }
  }();

  Future<SignInAnswer> _step(
    String name,
    Future<SignInReply> Function(SignInClient client) call,
  ) async {
    final turn = _turn;
    final SignInReply reply;
    // The step's own request is out: what is thrown then is of it, not of an end that was to go first.
    var asking = false;
    try {
      // Somebody who has been signed in meanwhile leaves nothing to try.
      if (await _wait() || turn != _turn) return _gone;
      asking = true;
      reply = await _ask(call);
      asking = false;
      // No wait where the reply is the host's: a `done` given up in one would be neither kept nor ended.
      if (reply case SignInReplyDone(data: AccessAppDone())) {
        if (await _endFirst() || turn != _turn) return _gone;
      }
    } on Object catch (error) {
      // Not the host's reply, so the client keeps its token and the host may have acted all the same.
      if (turn != _turn) return _gone;
      final waited = _waiting;
      if (asking && (error is SignInDenied || error is SignInHeld)) {
        // The app refused what may have signed somebody in: told now, as a reload would forget that it is owed.
        _owe();
        // That ends a sign-in that waits, so its steps are over: the flow is to begin again and say why.
        if (waited) return _ending(error);
      } else {
        _unsure = _paying == null;
      }
      return _noAnswer(name, error);
    }
    return turn != _turn ? _gone : _answer(reply);
  }

  /// What goes before a sign-in the app made itself is believed: it leaves the browser as it was, so what may be there is
  /// ended. True when somebody has been signed in meanwhile.
  Future<bool> _endFirst() {
    if (_unsure) _owe();
    return _wait();
  }

  Future<SignInAnswer> _answer(SignInReply reply) async {
    switch (reply) {
      case SignInReplyDone(:final data):
        if (await _keep(data)) return const SignInDone();
        _owe();
        // An Error is what the flow says "sign in failed" for; an exception would read as a server not reached.
        throw StateError('onDone failed: the sign-in was not kept.');
      case SignInReplyMore():
        return SignInMore(_offerOf(reply));
      case SignInReplyRefused():
        return _refusal(reply);
    }
  }

  /// [refusal], a [SignInDenied] or a [SignInHeld], saying that the waiting sign-in is gone.
  SignInAnswer _ending(Object refusal) => switch (refusal) {
    SignInHeld(:final seconds, :final reason) => SignInHeld(
      seconds,
      reason: reason,
      ended: true,
    ),
    _ => SignInDenied((refusal as SignInDenied).reason, ended: true),
  };

  /// The answer for what a call threw.
  SignInAnswer _noAnswer(String call, Object error) {
    switch (error) {
      // The app's own refusal, as `send` threw it.
      case final SignInDenied refusal:
        return refusal;
      case final SignInHeld wait:
        return wait;
    }
    if (error is SignInReplyError) {
      _tell(call, 'a reply that cannot be read: ${error.message}');
      return _unreadable;
    }
    _tell(call, 'no reply (${error.runtimeType})');
    return _unreachable;
  }

  /// The device's request for the host's [options], or null for options that cannot be read.
  PasskeyRequest? _requestOf(String options) {
    String fault;
    Object? decoded;
    try {
      decoded = jsonDecode(options);
      fault = 'not a JSON object';
    } on FormatException {
      // Its message quotes the text.
      fault = 'not JSON';
    }
    if (decoded is Map<String, Object?>) {
      try {
        return PasskeyRequest.fromJson(decoded, origin: _origin);
      } on FormatException catch (error) {
        // It names members, never values.
        fault = error.message;
      }
    }
    _tell(SignInCall.passkeyChallenge, 'the options cannot be read: $fault');
    return null;
  }

  /// Tells the developer the kind of a fault, and never a value of the request or the reply.
  void _tell(String call, String fault) {
    if (kDebugMode) debugPrint('AccessSignIn: $call: $fault');
  }

  SignInOffer _offerOf(SignInReplyMore more) => SignInOffer(
    methods: more.methods,
    next: more.next,
    endsIn: switch (more.endsInS) {
      final seconds? => Duration(seconds: seconds),
      null => null,
    },
    setup: SignInSetup.values.asNameMap()[more.setup],
    certificate: more.certificate,
    passwordLabel: _passwordLabel,
    passwordTab: _passwordTab,
  );

  SignInAnswer _refusal(SignInReplyRefused reply) => switch (reply.againInS) {
    final seconds? => SignInHeld(
      seconds,
      reason: reply.reason,
      ended: reply.ended,
    ),
    null => SignInDenied(reply.reason, ended: reply.ended),
  };
}
