import 'dart:typed_data';

import 'package:canoa_native/canoa_native.dart';
import 'package:coqui_transport_web/coqui_transport_web.dart';
import 'package:flutter/foundation.dart' show visibleForTesting;

import '../acp/client.dart';
import 'native_peer_bridge.dart';
import 'peer_proof.dart';

/// This app's own bridge: the Noise key of its home, run by the host library it carries.
NativePeerBridge _bridge = NativePeerBridge(CanoaNative.open);

/// Stands another bridge in, such as one opened on a library and home a test names.
@visibleForTesting
set browserPeerBridge(NativePeerBridge bridge) => _bridge = bridge;

Future<String?> browserMethodUnavailable(PeerMethod method) => _bridge.unreachable(method);

Future<String> localBrowserPeerId(PeerMethod method) => _bridge.localId(method);

Future<VerifiedPeer> verifyBrowserPeer(WebChannel channel, String expectedPeerId, PeerMethod method) =>
    provePeer(_bridge, channel, expectedPeerId, method: method);

Future<String> pairBrowserByPin(WebChannel channel, String pin) => pairByPin(_bridge, channel, pin);

/// A WebCrypto key signs secret bindings; this app binds with its Noise key (a [VerifiedPeer.noise] identity) and has none.
Future<({Uint8List spki, Future<Uint8List> Function(Uint8List message) sign})?> browserSecretSigner() async => null;
