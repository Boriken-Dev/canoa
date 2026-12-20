// The desktop app as a browser of a portal: a cookie jar over the app's HTTP client and WebSocket, so that the web app's sign-in,
// the host's list, the pairing and the channels run unchanged. The portal here is a loopback server that answers the way
// `docs/portal.md` says and refuses what it says it refuses (a request with no `Origin` of its own, one with no cookie).
@TestOn('vm')
library;

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:canoa/config/connection.dart';
import 'package:canoa/net/cookie_client.dart';
import 'package:canoa/shell/hosts/host_status.dart';
import 'package:canoa/served/portal_link.dart';
import 'package:canoa/served/portal_sign_in.dart';
import 'package:coqui_transport_web/coqui_transport_web.dart' show WebChannel;
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;

import 'fixtures/host_list.dart';

final _hostPeer = 'sha256:${'b' * 64}';
const _cookie = '__Host-canoa';

/// A portal on loopback with one account.
final class _Portal {
  _Portal._(this.server);

  final HttpServer server;
  final requests = <String>[];
  final paired = <String>[];
  String token = 'one';
  var tokens = 0;
  bool listed = true;

  String get origin => 'http://localhost:${server.port}';
  Uri get address => Uri.parse('$origin/');

  static Future<_Portal> start() async {
    final portal = _Portal._(await HttpServer.bind(InternetAddress.loopbackIPv4, 0));
    unawaited(portal._serve());
    return portal;
  }

  bool _own(HttpRequest request) => request.headers.value('origin') == origin;

  bool _signedIn(HttpRequest request) => request.cookies.any((cookie) => cookie.name == _cookie && cookie.value == token);

  Future<void> _serve() async {
    await for (final request in server) {
      requests.add('${request.method} ${request.uri.path}');
      try {
        await _answer(request);
      } on Object {
        await request.response.close();
      }
    }
  }

  Future<void> _answer(HttpRequest request) async {
    final response = request.response;
    switch ((request.method, request.uri.path)) {
      case ('GET', '/portal/session'):
        response.statusCode = _signedIn(request) ? 200 : 401;
      case ('GET', '/portal/methods'):
        response.write(jsonEncode({'methods': ['password']}));
      case ('POST', '/portal/login'):
        final form = Uri.splitQueryString(await utf8.decoder.bind(request).join());
        if (!_own(request)) {
          response.statusCode = 403;
          response.headers.set('Portal-Refusal', 'origin');
        } else if (form['user'] != 'ana' || form['password'] != 'correct horse') {
          response.statusCode = 401;
          response.headers.set('Portal-Refusal', 'credentials');
        } else {
          token = 'token-${++tokens}';
          response.statusCode = 303;
          response.headers.set('Location', '/');
          // Two cookies in one answer, a date with a comma in it among them: how a portal clears the pending one and opens the session.
          response.headers.add('Set-Cookie', '$_cookie=$token; HttpOnly; Secure; SameSite=Strict; Path=/');
          response.headers.add('Set-Cookie', '__Host-canoa-pending=; Max-Age=0; Expires=Thu, 01 Jan 1970 00:00:00 GMT; Path=/');
        }
      case ('GET', '/canoa.cfg'):
        if (!_signedIn(request)) {
          response.statusCode = 401;
        } else if (!listed) {
          response.statusCode = 404;
        } else {
          response.write(hostList({
            'peer': _hostPeer,
            'method': 'noise',
            'os': 'linux',
            'user': 'ana',
            'entries': [
              {'name': 'fixture', 'kind': 'agent', 'url': 'ws://localhost:${server.port}/portal/ws/entry/fixture'},
              {'name': '@control', 'kind': 'control', 'url': 'ws://localhost:${server.port}/portal/ws/control'},
            ],
          }));
        }
      case ('POST', '/portal/pair'):
        if (!_own(request) || !_signedIn(request)) {
          response.statusCode = _signedIn(request) ? 403 : 401;
        } else {
          final body = jsonDecode(await utf8.decoder.bind(request).join()) as Map<String, Object?>;
          paired.add(body['peer']! as String);
        }
      case ('GET', '/portal/ws/control'):
        if (!_own(request) || !_signedIn(request)) {
          response.statusCode = _signedIn(request) ? 403 : 401;
        } else {
          final socket = await WebSocketTransformer.upgrade(request);
          socket.listen((message) => socket.add('ana/control:$message'));
          return;
        }
      default:
        response.statusCode = 404;
    }
    await response.close();
  }

  Future<void> stop() => server.close(force: true);
}

void main() {
  late _Portal portal;
  late PortalLink link;

  setUp(() async {
    portal = await _Portal.start();
    link = PortalLink.at(portal.address, inner: http.Client());
  });

  tearDown(() async {
    PortalLinks.reset();
    link.close();
    await portal.stop();
  });

  test('signing in keeps the session cookie from a redirect and reads the result, which a client that follows redirects loses', () async {
    expect(await link.signIn.state(), isA<PortalNoSession>());
    final outcome = await link.signIn.submit({'method': 'password', 'user': 'ana', 'password': 'correct horse'});
    expect(outcome, isA<PortalIn>());
    expect(link.client.cookieHeader, '$_cookie=${portal.token}');
    expect(link.client.hasCookies, isTrue);
    expect(await link.signIn.state(), isA<PortalHasSession>());
  });

  test('a wrong password is the portal\'s refusal, and no cookie is kept', () async {
    final outcome = await link.signIn.submit({'method': 'password', 'user': 'ana', 'password': 'wrong'});
    expect(outcome, isA<PortalRefused>().having((refused) => refused.reason, 'reason', 'credentials'));
    expect(link.client.hasCookies, isFalse);
  });

  test('every request names the portal\'s own origin, as a browser\'s post does, and the cookie goes to that origin alone', () async {
    final seen = <String, String?>{};
    final other = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(() => other.close(force: true));
    unawaited(() async {
      await for (final request in other) {
        seen['cookie'] = request.headers.value('cookie');
        seen['origin'] = request.headers.value('origin');
        await request.response.close();
      }
    }());
    await link.signIn.submit({'method': 'password', 'user': 'ana', 'password': 'correct horse'});
    expect(link.client.originHeader, portal.origin);
    final elsewhere = await link.client.get(Uri.parse('http://127.0.0.1:${other.port}/'));
    expect(elsewhere.statusCode, 200);
    expect(seen, {'cookie': null, 'origin': null}, reason: 'the portal\'s cookie is for the portal');
  });

  test('forgetting the cookies is signing out as far as the client goes', () async {
    await link.signIn.submit({'method': 'password', 'user': 'ana', 'password': 'correct horse'});
    link.client.forget();
    expect(await link.signIn.state(), isA<PortalNoSession>());
  });

  test('a signed-in link reads the person\'s host, pairs the app\'s own key and reaches the control channel through the portal', () async {
    expect(await link.host(), isNull, reason: 'the list needs a session');
    await link.signIn.submit({'method': 'password', 'user': 'ana', 'password': 'correct horse'});
    final host = await link.host();
    expect(host, isNotNull);
    expect(host!.user, 'ana');
    expect(host.peer, _hostPeer);
    expect(host.control!.url, 'ws://localhost:${portal.server.port}/portal/ws/control');

    final session = link.session(host, localPeer: (method) async => 'sha256:${'c' * 64}');
    expect(await session.active(), isTrue);
    await session.pair(host.method);
    expect(portal.paired, ['sha256:${'c' * 64}']);

    final WebChannel channel = await link.dialer!(Uri.parse(host.control!.url), const Duration(seconds: 5), const []);
    addTearDown(channel.close);
    final echoed = channel.messages.first;
    await channel.send('hello');
    expect(await echoed, 'ana/control:hello');
  });

  test('a channel dialled without the jar is turned away: it has neither the cookie nor the origin', () async {
    await link.signIn.submit({'method': 'password', 'user': 'ana', 'password': 'correct horse'});
    await expectLater(WebSocket.connect('ws://localhost:${portal.server.port}/portal/ws/control'), throwsA(isA<WebSocketException>()));
  });

  test('a signed-in link is what a saved connection\'s address finds, and a signed-out one is not', () async {
    expect(PortalLinks.of(portal.address.toString()), isNull);
    await link.signIn.submit({'method': 'password', 'user': 'ana', 'password': 'correct horse'});
    PortalLinks.keep(link);
    expect(PortalLinks.of(portal.address.toString()), same(link));
    expect(PortalLinks.of('${portal.origin}/'), same(link));
    link.client.forget();
    expect(PortalLinks.of(portal.address.toString()), isNull);
  });

  test('a saved connection whose server asks for a sign-in is looked at with the jar once signed in, and says so before', () async {
    final connection = Connection(name: 'Work', kind: ConnectionKind.canoa, address: portal.address.toString(), peer: _hostPeer, method: 'noise');
    final before = await probeConnection(connection);
    expect(before.state, HostState.refused);
    expect(before.detail, contains('Sign in to a server'));
    await link.signIn.submit({'method': 'password', 'user': 'ana', 'password': 'correct horse'});
    PortalLinks.keep(link);
    final after = await probeConnection(connection);
    expect(after.state, HostState.online);
    expect(after.peer, _hostPeer);
  });

  group('the cookies a server sets', () {
    CookieClient client(String fields) {
      final inner = _Fixed({'set-cookie': fields});
      return CookieClient(Uri.parse('http://localhost:1/'), inner);
    }

    test('several in one field, with a date that holds a comma, are told apart', () async {
      final jar = client('a=1; Path=/; Expires=Wed, 21 Oct 2099 07:28:00 GMT, b=2; HttpOnly');
      await jar.get(Uri.parse('http://localhost:1/'));
      expect(jar.cookieHeader, 'a=1; b=2');
    });

    test('an empty value, Max-Age 0 and a date in the past each remove a cookie', () async {
      final inner = _Fixed({'set-cookie': 'a=1, b=2, c=3'});
      final jar = CookieClient(Uri.parse('http://localhost:1/'), inner);
      await jar.get(Uri.parse('http://localhost:1/'));
      expect(jar.cookieHeader, 'a=1; b=2; c=3');
      inner.headers = {'set-cookie': 'a=; Path=/, b=2; Max-Age=0, c=3; Expires=Thu, 01 Jan 1970 00:00:00 GMT'};
      await jar.get(Uri.parse('http://localhost:1/'));
      expect(jar.cookieHeader, isNull);
    });
  });
}

/// A client whose every answer carries [headers].
final class _Fixed extends http.BaseClient {
  _Fixed(this.headers);

  Map<String, String> headers;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async => http.StreamedResponse(const Stream.empty(), 200, headers: headers);
}
