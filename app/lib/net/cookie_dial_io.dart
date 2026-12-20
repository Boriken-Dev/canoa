import 'package:coqui_transport_web/coqui_transport_web.dart';
import 'package:web_socket_channel/io.dart';

import 'cookie_client.dart';

WebDialer? cookieWebSocketDialer(CookieClient client) => (uri, timeout, pins) => openWebSocketChannel(
  uri,
  timeout,
  pins,
  connector: (target, protocols) => IOWebSocketChannel.connect(target, protocols: protocols, headers: client.socketHeaders),
);
