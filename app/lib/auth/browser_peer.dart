import 'dart:typed_data';

import 'package:coqui_transport_web/coqui_transport_web.dart';

import '../acp/client.dart';
import 'browser_peer_io.dart'
    if (dart.library.js_interop) 'browser_peer_web.dart' as platform;
import 'peer_proof.dart';

export 'peer_proof.dart' show MethodUnavailable, PeerMethod;

/// Pinned application-layer Coqui peer proof by [method], executed BEFORE ACP, ending in the channel ACP must
/// use. A browser runs it with its own keys; the desktop app with its home's Noise key, through the host library.
Future<VerifiedPeer> verifyBrowserPeer(WebChannel channel, String expectedPeerId, PeerMethod method) =>
    platform.verifyBrowserPeer(channel, expectedPeerId, method);

/// Why this browser cannot prove by [method], or null; asked before any connection.
Future<String?> browserMethodUnavailable(PeerMethod method) => platform.browserMethodUnavailable(method);

/// Shows the local public identity under [method] for explicit pairing on the agent host.
Future<String> localBrowserPeerId(PeerMethod method) => platform.localBrowserPeerId(method);

/// Pairs this runtime's Noise key by a typed PIN on [channel], and answers the id the other machine proved.
Future<String> pairBrowserByPin(WebChannel channel, String pin) => platform.pairBrowserByPin(channel, pin);

/// What signs secret bindings for this page's own WebCrypto identity, or null where this build has none to sign with
/// (the desktop app binds with its Noise key instead) or no WebCrypto. Secret prompts are then not offered by this signer.
Future<({Uint8List spki, Future<Uint8List> Function(Uint8List message) sign})?> browserSecretSigner() => platform.browserSecretSigner();
