// The desktop app's WebSocket to a portal goes where the app's other links to a remote host go: carried by the host the app runs
// (`network/tunnel`), so the system's proxy and its login apply, with the portal's cookie and origin on the upgrade. The host here
// is a link that answers `network/tunnel` with the port of a stand-in tunnel; the portal's server is on loopback but is addressed by
// a name that only the tunnel can reach, so a dial that did not go through it fails.
@TestOn('vm')
library;

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:canoa/desktop/host_control.dart';
import 'package:canoa/desktop/host_tool.dart';
import 'package:canoa/net/system_dial.dart';
import 'package:canoa/served/portal_link.dart';
import 'package:coqui_transport_web/coqui_transport_web.dart' show WebChannel;
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;

const _name = 'portal.test';
const _token = 'tunnel-token-0123';
const _cookie = '__Host-canoa=abc';

/// A host's control link that answers `network/tunnel` with a tunnel's port and token, and keeps what it was asked.
final class _Host implements HostLink {
  _Host(this.port);

  final int port;
  final asked = <Map<String, Object?>>[];
  final _out = StreamController<String>();

  @override
  Stream<String> get messages => _out.stream;

  @override
  Future<void> send(String message) async {
    final request = jsonDecode(message) as Map<String, Object?>;
    final result = request['method'] == 'network/tunnel' ? {'port': port, 'token': _token} : <String, Object?>{};
    if (request['method'] == 'network/tunnel') asked.add((request['params']! as Map).cast<String, Object?>());
    _out.add(jsonEncode({'jsonrpc': '2.0', 'id': request['id'], 'result': result}));
  }

  @override
  Future<void> close() async => _out.close();
}

/// What the host's tunnel is: it carries a connection to [target] only when it begins with the token it gave.
final class _Tunnel {
  _Tunnel._(this._server, this._target);

  final ServerSocket _server;
  final int _target;
  var carried = 0;

  static Future<_Tunnel> start(int target) async {
    final tunnel = _Tunnel._(await ServerSocket.bind(InternetAddress.loopbackIPv4, 0), target);
    tunnel._server.listen(tunnel._serve);
    return tunnel;
  }

  int get port => _server.port;

  Future<void> _serve(Socket client) async {
    final queue = StreamIterator<List<int>>(client);
    var head = <int>[];
    while (head.length < _token.length) {
      if (!await queue.moveNext()) return client.destroy();
      head = [...head, ...queue.current];
    }
    if (utf8.decode(head.sublist(0, _token.length)) != _token) return client.destroy();
    carried++;
    final target = await Socket.connect(InternetAddress.loopbackIPv4, _target);
    if (head.length > _token.length) target.add(head.sublist(_token.length));
    unawaited(target.addStream(_rest(queue)).whenComplete(target.destroy));
    unawaited(client.addStream(target).whenComplete(client.destroy));
  }

  static Stream<List<int>> _rest(StreamIterator<List<int>> queue) async* {
    while (await queue.moveNext()) {
      yield queue.current;
    }
  }

  Future<void> close() => _server.close();
}

void main() {
  late HttpServer portal;
  late _Tunnel tunnel;
  late _Host host;
  late String origin;
  final upgrades = <({String? origin, String? cookie})>[];

  setUp(() async {
    portal = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    origin = 'http://$_name:${portal.port}';
    unawaited(() async {
      await for (final request in portal) {
        upgrades.add((origin: request.headers.value('origin'), cookie: request.headers.value('cookie')));
        if (request.headers.value('origin') != origin || request.headers.value('cookie') != _cookie) {
          request.response.statusCode = 403;
          await request.response.close();
          continue;
        }
        final socket = await WebSocketTransformer.upgrade(request);
        socket.listen((message) => socket.add('echo:$message'));
      }
    }());
    tunnel = await _Tunnel.start(portal.port);
    host = _Host(tunnel.port);
  });

  tearDown(() async {
    resetSystemDial();
    PortalLinks.reset();
    await tunnel.close();
    await portal.close(force: true);
    upgrades.clear();
  });

  Future<String> echoed(WebChannel channel) async {
    addTearDown(channel.close);
    final reply = channel.messages.first.timeout(const Duration(seconds: 5));
    await channel.send('hi');
    return reply;
  }

  test('with a host that carries the app\'s connections, the portal\'s WebSocket is carried by it, with the cookie and the origin', () async {
    useHostDials(HostControl.dialing(() async => host));
    final link = PortalLink.at(Uri.parse('$origin/'), inner: http.Client(), cookies: _cookie);
    addTearDown(link.close);

    final channel = await link.dialer!(Uri.parse('ws://$_name:${portal.port}/portal/ws/control'), const Duration(seconds: 5), const []);
    expect(await echoed(channel), 'echo:hi');

    expect(tunnel.carried, 1, reason: 'the connection went through the tunnel the host gave');
    expect(host.asked.single['url'], '$origin/', reason: 'the host was asked to carry a connection to the portal\'s address');
    expect(upgrades.single, (origin: origin, cookie: _cookie), reason: 'the upgrade is a signed-in browser\'s of the portal\'s own origin');
  });

  test('without one it is dialled directly, and an address only the tunnel reaches fails: the first test did not pass by going round it', () async {
    final link = PortalLink.at(Uri.parse('$origin/'), inner: http.Client(), cookies: _cookie);
    addTearDown(link.close);
    await expectLater(
      link.dialer!(Uri.parse('ws://$_name:${portal.port}/portal/ws/control'), const Duration(seconds: 3), const []),
      throwsA(anything),
    );
    expect(tunnel.carried, 0);
    expect(host.asked, isEmpty);
  });

  test('a loopback portal is the app\'s own to dial: the host is not asked to carry it', () async {
    useHostDials(HostControl.dialing(() async => host));
    final base = Uri.parse('http://localhost:${portal.port}/');
    // The stand-in checks the origin it was named by, so this one is refused after the upgrade is asked: what is shown is the route.
    final link = PortalLink.at(base, inner: http.Client(), cookies: _cookie);
    addTearDown(link.close);
    await expectLater(
      link.dialer!(Uri.parse('ws://localhost:${portal.port}/portal/ws/control'), const Duration(seconds: 3), const []),
      throwsA(anything),
    );
    expect(host.asked, isEmpty);
    expect(upgrades.single.origin, 'http://localhost:${portal.port}');
  });
}
