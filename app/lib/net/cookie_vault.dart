import 'dart:async';
import 'dart:convert';

import 'package:coqui_acp/secret.dart';
import 'package:coqui_acp_chat_ui/accounts.dart' show SealedSignInAsk;

import '../desktop/control_client.dart' show ControlFailed;
import '../secrets/secrets_host.dart';

/// Where the cookies of a server the app signed in to are kept between runs: a session is a credential, so it is kept where the
/// app keeps its secrets, never in a file of its own.
abstract interface class CookieVault {
  /// The jar kept for the server at [origin], as a `Cookie` header; null when none is kept or the vault cannot be read.
  Future<String?> load(String origin);

  /// Keeps [cookies] for [origin]; null forgets what was kept. Whether it could be kept: a vault that cannot keep it says no, and the
  /// jar then lives as long as the app runs.
  Future<bool> save(String origin, String? cookies);
}

/// The vault of the host this app runs: its secrets (`secrets/*`), in the entry the host keeps what is "remembered" in, which is the
/// operating system's store unless the person's settings name another.
final class SecretsCookieVault implements CookieVault {
  SecretsCookieVault(this._secrets, {this.provider = 'system'});

  final SecretsHost _secrets;

  /// The entry that keeps it: `[secrets] store`'s default.
  final String provider;

  /// The name a server's jar is kept under.
  static String nameOf(String origin) => 'portal-cookies:$origin';

  @override
  Future<String?> load(String origin) async {
    try {
      final value = await _secrets.reveal(provider, nameOf(origin));
      return value.isEmpty ? null : value;
    } on ControlFailed {
      return null;
    } on Object {
      return null;
    }
  }

  @override
  Future<bool> save(String origin, String? cookies) async {
    final name = nameOf(origin);
    try {
      if (cookies == null) {
        await _secrets.forget(provider, name);
        return true;
      }
      return await _set(name, cookies);
    } on Object {
      return false;
    }
  }

  /// Sets [name] through the host's own form, which the app answers itself with the value, sealed to the key that proved the link, as
  /// it would for the person who typed it.
  Future<bool> _set(String name, String value) async {
    final run = _secrets.set(provider: provider, name: name);
    final asked = Completer<void>();
    void looked() {
      if (run.asking != null || !run.running) {
        if (!asked.isCompleted) asked.complete();
      }
    }

    run.addListener(looked);
    try {
      looked();
      await asked.future.timeout(const Duration(seconds: 30));
      final asking = run.asking;
      if (asking == null) return false;
      run.answer(await answerValueForm(asking, value));
      final ended = Completer<void>();
      void finished() {
        if (!run.running && !ended.isCompleted) ended.complete();
      }

      run.addListener(finished);
      finished();
      await ended.future.timeout(const Duration(seconds: 30));
      return run.done;
    } on Object {
      run.cancel();
      return false;
    } finally {
      run.removeListener(looked);
    }
  }
}

/// The app's answer to the host's form for one value: [value] in its `value` field, sealed, and `store` for how long to keep it
/// when the form offers that way (an entry that keeps what it is given).
Future<AcpSecretAccepted> answerValueForm(SealedSignInAsk asking, String value) async {
  final environment = asking.environment;
  final seconds = environment.seconds;
  final collector = await environment.verifier.collector(
    environment.expected,
    AcpSecretMethod.request,
    asking.request.context,
    asking.request.recipient,
    seconds,
  );
  final sealed = {'value': await collector.seal('value', value)};
  final plain = jsonEncode({if (_offersStore(asking.request.context.schema)) 'keep': 'store'});
  final auth = await collector.authenticate(environment.prover, plain, sealed, seconds);
  return AcpSecretAccepted(plain, sealed, auth);
}

/// Whether the form's `keep` field offers `store`, the way to keep a value in the entry's own store.
bool _offersStore(String schema) {
  try {
    final form = jsonDecode(schema);
    if (form is! Map) return false;
    final properties = form['properties'];
    final keep = properties is Map ? properties['keep'] : null;
    final options = keep is Map ? keep['oneOf'] : null;
    return options is List && options.any((option) => option is Map && option['const'] == 'store');
  } on FormatException {
    return false;
  }
}
