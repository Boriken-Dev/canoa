import 'package:caney_player/caney_player.dart';
import 'package:caney_player/src/scrub.dart';
import 'package:flutter_test/flutter_test.dart';

/// What an engine may say of an address from inside a list or a manifest, which the way itself does not hold.
void main() {
  final way = PlayerWay(
    name: 'a',
    address: Uri.parse('https://user7:passw0rd@media.example/list.m3u8?t=abcd'),
    packaging: Packaging.hls,
  );

  for (final (name, said, secret) in [
    (
      'a path with a bracket',
      'GET https://cdn.example/a(1)/TICKETabc/s.ts failed',
      'TICKETabc',
    ),
    (
      'an IPv6 host',
      'GET http://[fd00::1]:8080/TICKETabc/s.ts failed',
      'TICKETabc',
    ),
    (
      'a path with a quote',
      "GET https://cdn.example/it's/TICKETabc.ts failed",
      'TICKETabc',
    ),
    (
      'a part with a query',
      'loading seg1.ts?sig=TICKETabc failed',
      'TICKETabc',
    ),
    (
      'a part without a scheme',
      'loading //cdn.example/TICKETabc failed',
      'TICKETabc',
    ),
    ('a path alone', 'loading /TICKETabc/s.ts] failed', 'TICKETabc'),
    (
      'the name and password of the way',
      'login user7:passw0rd refused',
      'passw0rd',
    ),
    ('the password alone', 'the password passw0rd was refused', 'passw0rd'),
  ]) {
    test(name, () {
      expect(scrub(said, way), isNot(contains(secret)));
    });
  }

  test('the words around an address stay', () {
    expect(
      scrub('dash.js 28: "http://[fd00::1]/TICKETabc" is not available', way),
      'dash.js 28: "…" is not available',
    );
  });

  for (final (name, address, secret) in [
    (
      'non-UTF-8 in path',
      'http://m.example/caf%E9secret.m3u8',
      'caf%E9secret.m3u8',
    ),
    ('non-UTF-8 in query', 'http://m.example/a.m3u8?t=%E9secret', '%E9secret'),
    ('stray percent in query', 'http://m.example/a.m3u8?t=100%', '100%'),
    ('truncated escape in path', 'http://m.example/tok%2.m3u8', 'tok%2.m3u8'),
    (
      'non-UTF-8 in userInfo',
      'http://user%E9:pass%E9@m.example/a.m3u8',
      'pass%E9',
    ),
    (
      'encoded secret in path and query',
      'http://m.example/my%20secret.m3u8?t=tok%201234',
      'my secret.m3u8',
    ),
  ]) {
    test('scrub does not throw on $name and still removes the secret', () {
      final weird = PlayerWay(
        name: 'w',
        address: Uri.parse(address),
        packaging: Packaging.hls,
      );
      expect(scrub('failed on $secret here', weird), 'failed on … here');
    });
  }

  test('scrub does not throw on a non-UTF-8 subtitle address', () {
    final weird = PlayerWay(
      name: 'w',
      address: Uri.parse('http://m.example/a.m3u8'),
      packaging: Packaging.hls,
      subtitles: [
        SubtitleFile(address: Uri.parse('http://m.example/caf%E9.srt')),
      ],
    );
    expect(scrub('failed on caf%E9.srt here', weird), 'failed on … here');
  });
}
