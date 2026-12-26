import 'package:caney/sign_in.dart';
import 'package:flutter/foundation.dart';

/// Who may use the app, asked of the app's own server. Used when `signInFirst` in `main.dart` is true.
///
/// What fails here throws, and the screen says that the server cannot be reached. A code, a passkey or a certificate is a
/// method more in [offer] and an override more.
class Backend extends SignInBackend {
  /// Null when somebody is signed in already.
  @override
  Future<SignInOffer?> offer() async =>
      const SignInOffer(methods: ['password']);

  /// A stand-in until there is a server: any name with the password `demo`, and nobody in a release build.
  @override
  Future<SignInAnswer> password(String account, String password) async =>
      kDebugMode && password == 'demo'
      ? const SignInDone()
      : const SignInDenied('failed');
}
