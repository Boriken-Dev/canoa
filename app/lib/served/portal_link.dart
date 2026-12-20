import 'package:coqui_transport_web/coqui_transport_web.dart' show WebDialer;
import 'package:http/http.dart' as http;

import '../acp/client.dart' show VerifyAcpPeer;
import '../acp/served_host.dart';
import '../auth/peer_proof.dart' show PeerMethod;
import '../desktop/host_control.dart';
import '../net/cookie_client.dart';
import '../net/cookie_dial.dart';
import '../net/system_http.dart';
import 'portal_session.dart';
import 'portal_sign_in.dart';
import 'served_control.dart';

/// A portal the desktop app is a browser of: the app's HTTP client with a cookie jar for that server alone, over which the same
/// sign-in, pairing and channels the web app runs in a page run in the app.
///
/// The web app has the browser's `fetch` and WebSocket, which keep the cookies and send `Origin` themselves; here [client] does the
/// first and [dialer] the second, and [PortalSignInClient] and [PortalSession] are the web app's own code.
final class PortalLink {
  PortalLink._(this.base, this.client);

  /// A link to the portal at [address] (see [baseOf]), sending through [inner], the app's own client when null.
  factory PortalLink.at(Uri address, {http.Client? inner}) {
    final base = baseOf(address.toString());
    if (base == null) throw ArgumentError.value(address, 'address', 'not a portal address');
    return PortalLink._(base, CookieClient(base, inner ?? systemHttpClient()));
  }

  /// The portal's own address, `scheme://host:port/` with a path that ends in `/` (a prefix the portal is mounted under); every
  /// path the portal's routes name is resolved against it. Null for text that is not an `http` or `https` address with a host and
  /// no user name or password.
  static Uri? baseOf(String text) {
    final uri = Uri.tryParse(text.trim());
    if (uri == null || !{'http', 'https'}.contains(uri.scheme) || uri.host.isEmpty || uri.userInfo.isNotEmpty) return null;
    final path = uri.path.endsWith('/') ? uri.path : '${uri.path}/';
    return Uri(scheme: uri.scheme, host: uri.host, port: uri.hasPort ? uri.port : null, path: path);
  }

  /// The portal's address.
  final Uri base;

  /// Sends the requests with the portal's cookies.
  final CookieClient client;

  /// The sign-in's requests, over [client].
  late final PortalSignInClient signIn = PortalSignInClient(base: base, client: client);

  /// The WebSocket dialler for the portal's channels, or null where the browser dials them.
  WebDialer? get dialer => cookieWebSocketDialer(client);

  /// The person's host as the portal lists it (`Brand.configFile`), which starts it; null when nobody is signed in or the address
  /// is no portal's.
  Future<ServedHost?> host() => loadServedHost(base: base, client: client, signedOut: (_) {});

  /// What a signed-in app does of the portal: its session check, pairing and the retry after a first refusal. [localPeer] is this
  /// app's own key's id under a method.
  PortalSession session(ServedHost host, {required Future<String> Function(PeerMethod method) localPeer, void Function(Uri login)? signedOut}) =>
      PortalSession(user: host.user ?? '', base: base, client: client, navigate: signedOut, localPeer: localPeer);

  /// The person's host's control channel through the portal, as a page behind one has it. [verify] stands in for the key proof
  /// where a test has none.
  HostControl control(ServedHost host, {PortalSession? session, VerifyAcpPeer? verify}) =>
      servedControl(host, verify: verify, dialer: dialer, failed: session?.active);

  void close() => client.close();
}

/// The portals the app has signed in to, by address, so that what looks at a saved connection (its status, a session on it) uses
/// the cookies its sign-in earned. They live as long as the app does.
final class PortalLinks {
  const PortalLinks._();

  static final Map<String, PortalLink> _links = {};

  /// The link signed in to the portal at [address], or null.
  static PortalLink? of(String address) {
    final base = PortalLink.baseOf(address);
    final link = base == null ? null : _links['$base'];
    return link != null && link.client.hasCookies ? link : null;
  }

  static void keep(PortalLink link) {
    _links['${link.base}']?.close();
    _links['${link.base}'] = link;
  }

  /// Forgets every link, for a test.
  static void reset() {
    for (final link in _links.values) {
      link.close();
    }
    _links.clear();
  }
}
