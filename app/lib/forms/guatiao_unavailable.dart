/// Why forms cannot be drawn: the library or module that carries guatiao's functions did not load.
///
/// [key] is the app's text for it (`form.unavailable.native` or `form.unavailable.web`) and [why] what the loader said, which the text
/// carries, so the person reads it in their own language.
final class GuatiaoUnavailable implements Exception {
  const GuatiaoUnavailable(this.key, this.why);

  final String key, why;

  @override
  String toString() => 'guatiao is not available ($key): $why';
}
