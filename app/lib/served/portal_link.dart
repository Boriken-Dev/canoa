import 'dart:async';

import 'package:coqui_transport_web/coqui_transport_web.dart' show WebDialer;
import 'package:http/http.dart' as http;

import '../acp/client.dart' show VerifyAcpPeer;
import '../acp/served_host.dart';
import '../auth/peer_proof.dart' show PeerMethod;
import '../desktop/control_client.dart';
import '../desktop/host_control.dart';
import '../net/cookie_client.dart';
import '../net/cookie_dial.dart';
import '../net/cookie_vault.dart';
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

  /// A link to the portal at [address] (see [baseOf]), sending through [inner], the app's own client when null. [cookies] is a jar
  /// kept from an earlier run (`CookieClient.cookieHeader`).
  factory PortalLink.at(Uri address, {http.Client? inner, String? cookies}) {
    final base = baseOf(address.toString());
    if (base == null) throw ArgumentError.value(address, 'address', 'not a portal address');
    late final PortalLink link;
    link = PortalLink._(base, CookieClient(base, inner ?? systemHttpClient(), cookies: cookies, onChange: (jar) => link._jarChanged(jar)));
    return link;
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

  bool _kept = false;

  /// Keeps the jar in the vault as it changes, once the sign-in is one the app keeps (`PortalLinks.keep`).
  void _jarChanged(String? jar) {
    if (_kept) unawaited(PortalLinks.vault?.save(client.originHeader, jar));
  }

  /// The sign-in's requests, over [client].
  late final PortalSignInClient signIn = PortalSignInClient(base: base, client: client);

  /// The WebSocket dialler for the portal's channels, or null where the browser dials them. It follows the system's proxy and
  /// tunnels as the app's other links do (`systemWebSocketDialer`).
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

  /// Has the person's host take this app's own key. A host that has met the key proves it at once, and there is nothing to do; any
  /// other turns the key away at the proof, which is how it learns the key is waiting, and the portal then accepts it (`/portal/pair`).
  /// Throws [PortalPairingFailed] or [PortalSignedOut] when it cannot. [verify] stands in for the key proof where a test has none.
  Future<void> introduce(ServedHost host, {required Future<String> Function(PeerMethod method) localPeer, VerifyAcpPeer? verify}) async {
    if (await _proves(host, verify)) return;
    await session(host, localPeer: localPeer).pair(host.method);
  }

  Future<bool> _proves(ServedHost host, VerifyAcpPeer? verify) async {
    try {
      final link = await dialServedControl(host, verify: verify, dialer: dialer);
      // By Noise the dial finishes before the host decides about the key, so a turned-away key has a link until the host ends it:
      // the key is the host's own once a request on it is answered, and not when the link ends first.
      final client = ControlClient(link, timeout: const Duration(seconds: 3));
      try {
        await client.call('host/grants');
        return true;
      } on ControlFailed {
        return true;
      } on TimeoutException {
        return true;
      } finally {
        await client.close();
      }
    } on Object {
      return false;
    }
  }

  void close() => client.close();
}

/// The portals the app has signed in to, by address, so that what looks at a saved connection (its status, a session on it) uses
/// the cookies its sign-in earned. They live as long as the app does, and their cookies, kept in [vault], longer.
final class PortalLinks {
  const PortalLinks._();

  static final Map<String, PortalLink> _links = {};

  /// Where the cookies of the portals signed in to are kept between runs, once the app has somewhere (its host's secrets); null keeps
  /// them in memory alone.
  static CookieVault? vault;

  /// The link signed in to the portal at [address], or null.
  static PortalLink? of(String address) {
    final base = PortalLink.baseOf(address);
    final link = base == null ? null : _links['$base'];
    return link != null && link.client.hasCookies ? link : null;
  }

  /// [of], else the link a jar kept by an earlier run signs in again: its session is asked about, and a jar the portal no longer
  /// honours is forgotten. Null when nobody is signed in, or the portal cannot be asked.
  static Future<PortalLink?> restore(String address, {http.Client? inner}) async {
    final live = of(address);
    if (live != null) return live;
    final base = PortalLink.baseOf(address);
    final kept = vault;
    if (base == null || kept == null) return null;
    final origin = base.origin;
    final cookies = await kept.load(origin);
    if (cookies == null) return null;
    final link = PortalLink.at(base, inner: inner, cookies: cookies);
    try {
      final state = await link.signIn.state();
      if (state is PortalHasSession) {
        keep(link, save: false);
        return link;
      }
      if (state is PortalNoSession) await kept.save(origin, null);
    } on Object {
      // The portal could not be asked: the jar stays kept for the next look.
    }
    link.close();
    return null;
  }

  /// Keeps [link], which has signed in: its cookies are put in [vault] now and again whenever they change.
  static void keep(PortalLink link, {bool save = true}) {
    _links['${link.base}']?.close();
    _links['${link.base}'] = link;
    link._kept = true;
    if (save) unawaited(vault?.save(link.client.originHeader, link.client.cookieHeader));
  }

  /// Forgets every link, for a test; what the vault holds is not touched.
  static void reset() {
    for (final link in _links.values) {
      link._kept = false;
      link.close();
    }
    _links.clear();
  }
}
