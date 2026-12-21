import 'package:coqui_transport_web/coqui_transport_web.dart';
import 'package:web_socket_channel/io.dart';

import 'cookie_client.dart';
import 'system_dial.dart';

/// The jar's cookies and origin go with the upgrade. The WebSocket then goes where the app's other links go: through the host this
/// app runs, which follows the system's proxy and its login and makes the TLS (`network/tunnel`), and straight where there is none.
WebDialer? cookieWebSocketDialer(CookieClient client) => (uri, timeout, pins) {
  final carried = systemWebSocketDialer(headers: () => client.socketHeaders);
  return (carried ?? _own(client))(uri, timeout, pins);
};

WebDialer _own(CookieClient client) => (uri, timeout, pins) => openWebSocketChannel(
  uri,
  timeout,
  pins,
  connector: (target, protocols) => IOWebSocketChannel.connect(target, protocols: protocols, headers: client.socketHeaders),
);
