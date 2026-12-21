import 'package:http/http.dart' as http;

/// An HTTP client that is one server's browser: it keeps the cookies that server sets and sends them back, and says which origin it
/// is speaking from, as the portal asks of a sign-in, a pairing and a channel (`docs/portal.md`, "Keeps the browser signed in").
///
/// A browser does this itself, so the web app has no use for it; the desktop app wraps its own client in one so that
/// [PortalSignInClient] and [PortalSession] run unchanged. The jar holds the cookies of [origin] alone and sends them to it alone;
/// a request to any other address goes through without them. The jar is in memory; [onChange] hands it to whatever keeps it between
/// runs (`CookieVault`), and [cookies] is what that kept.
final class CookieClient extends http.BaseClient {
  /// [inner] sends the requests (the app's own, `systemHttpClient()`); closing this closes it. [cookies] is a jar kept from an earlier
  /// run, in the form of [cookieHeader].
  CookieClient(this.origin, this._inner, {String? cookies, this.onChange}) {
    if (cookies != null) _jar.addAll(parseCookieHeader(cookies));
  }

  /// The server this client is a browser of, as `scheme://host:port`.
  final Uri origin;

  /// Told the jar as [cookieHeader] says it (null when it is empty) each time it changes.
  final void Function(String? cookies)? onChange;

  final http.Client _inner;
  final Map<String, String> _jar = {};

  /// The cookies of a `Cookie` header, `name=value; name=value`; a part with no name or no `=` is none.
  static Map<String, String> parseCookieHeader(String header) {
    final jar = <String, String>{};
    for (final part in header.split(';')) {
      final equals = part.indexOf('=');
      if (equals <= 0) continue;
      jar[part.substring(0, equals).trim()] = part.substring(equals + 1).trim();
    }
    return jar;
  }

  /// The `Origin` header a request from this client carries.
  String get originHeader => origin.origin;

  /// The cookies the server has set, as a `Cookie` header, or null when it has set none.
  String? get cookieHeader => _jar.isEmpty ? null : _jar.entries.map((entry) => '${entry.key}=${entry.value}').join('; ');

  /// The headers a WebSocket to this server carries: what a browser sends on its own.
  Map<String, String> get socketHeaders => {'Origin': originHeader, 'Cookie': ?cookieHeader};

  /// Whether the server has set a cookie that is still held.
  bool get hasCookies => _jar.isNotEmpty;

  /// Forgets every cookie: the sign-in is over as far as this client is concerned.
  void forget() {
    if (_jar.isEmpty) return;
    _jar.clear();
    onChange?.call(null);
  }

  bool _speaksTo(Uri url) => url.scheme == origin.scheme && url.host == origin.host && url.port == origin.port;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final ours = _speaksTo(request.url);
    if (ours) {
      // A redirect is answered by the portal with the cookie it sets: following it here would drop that answer.
      request.followRedirects = false;
      request.headers.putIfAbsent('Origin', () => originHeader);
      final cookies = cookieHeader;
      if (cookies != null) request.headers['Cookie'] = cookies;
    }
    final response = await _inner.send(request);
    final set = response.headers['set-cookie'];
    if (ours && set != null) _take(set);
    return response;
  }

  // Several `Set-Cookie` fields reach `package:http` joined by a comma, which an `Expires` date also holds: a comma that starts
  // another cookie is one followed by a name and `=`.
  static final _between = RegExp(r',(?=\s*[^;,=\s]+=)');

  void _take(String fields) {
    final before = cookieHeader;
    for (final field in fields.split(_between)) {
      final parts = field.split(';');
      final pair = parts.first;
      final equals = pair.indexOf('=');
      if (equals <= 0) continue;
      final name = pair.substring(0, equals).trim();
      final value = pair.substring(equals + 1).trim();
      var gone = value.isEmpty;
      for (final attribute in parts.skip(1)) {
        final at = attribute.indexOf('=');
        final key = (at < 0 ? attribute : attribute.substring(0, at)).trim().toLowerCase();
        final text = at < 0 ? '' : attribute.substring(at + 1).trim();
        if (key == 'max-age' && (int.tryParse(text) ?? 1) <= 0) gone = true;
        if (key == 'expires') {
          final until = _date(text);
          if (until != null && !until.isAfter(DateTime.now().toUtc())) gone = true;
        }
      }
      if (gone) {
        _jar.remove(name);
      } else {
        _jar[name] = value;
      }
    }
    if (cookieHeader != before) onChange?.call(cookieHeader);
  }

  static const _months = ['jan', 'feb', 'mar', 'apr', 'may', 'jun', 'jul', 'aug', 'sep', 'oct', 'nov', 'dec'];

  // `Wed, 21 Oct 2026 07:28:00 GMT`, the form servers send; anything else is no date.
  static DateTime? _date(String text) {
    final match = RegExp(r'(\d{1,2})[ -]([A-Za-z]{3})[a-z]*[ -](\d{4}) (\d{2}):(\d{2}):(\d{2})').firstMatch(text);
    if (match == null) return null;
    final month = _months.indexOf(match[2]!.toLowerCase());
    if (month < 0) return null;
    return DateTime.utc(
      int.parse(match[3]!),
      month + 1,
      int.parse(match[1]!),
      int.parse(match[4]!),
      int.parse(match[5]!),
      int.parse(match[6]!),
    );
  }

  @override
  void close() => _inner.close();
}
