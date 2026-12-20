import 'package:coqui_transport_web/coqui_transport_web.dart';

import 'cookie_client.dart';
import 'cookie_dial_stub.dart' if (dart.library.io) 'cookie_dial_io.dart' as platform;

/// A WebSocket dialler that sends [client]'s cookies and origin with the upgrade, as a browser does for a page of that server: the
/// portal's channels (`/portal/ws/control`, `/portal/ws/entry/NAME`) open only for a signed-in browser of the portal's own origin.
/// Null where a page's WebSockets are its browser's own.
WebDialer? cookieWebSocketDialer(CookieClient client) => platform.cookieWebSocketDialer(client);
