import '../auth/browser_peer.dart';
import 'package:coqui_transport_web/coqui_transport_web.dart';
import '../net/system_dial.dart';
import 'client.dart';
import 'connect.dart';

/// Connect using the real non-extractable browser key of [method] and an explicitly pinned peer ID. There is no TOFU and no
/// automatic pairing. A method this browser cannot run fails before any connection, and no other method is tried.
Future<VerifiedAgent> connectBrowserAcp(
  WebEndpoints endpoints, {
  required String pinnedPeerId,
  required PeerMethod method,
  Duration timeout = const Duration(seconds: 10),
  AgentDecider? decider,
  AgentElicitor? elicitor,
  AgentSecrets? secrets,
  Map<String, Object?> initializeMeta = const {},
}) async {
  final why = await browserMethodUnavailable(method);
  if (why != null) throw MethodUnavailable(method, why);
  return connectVerifiedAcp(
    endpoints, expectedPeerId: pinnedPeerId,
    verifyPeer: (channel, expected) => verifyBrowserPeer(channel, expected, method),
    timeout: timeout, decider: decider, elicitor: elicitor, secrets: secrets, initializeMeta: initializeMeta,
  );
}

/// As [connectBrowserAcp] for an entry on a pipe or Unix socket, [pipe] being the `pipe:NAME` or `unix:PATH` the host printed.
Future<VerifiedAgent> connectBrowserAcpOverPipe(
  String pipe, {
  required String pinnedPeerId,
  required PeerMethod method,
  Duration timeout = const Duration(seconds: 10),
  AgentDecider? decider,
  AgentElicitor? elicitor,
  AgentSecrets? secrets,
  Map<String, Object?> initializeMeta = const {},
}) async {
  final why = await browserMethodUnavailable(method);
  if (why != null) throw MethodUnavailable(method, why);
  return connectVerifiedAcpOverPipe(
    pipe, expectedPeerId: pinnedPeerId,
    verifyPeer: (channel, expected) => verifyBrowserPeer(channel, expected, method),
    timeout: timeout, decider: decider, elicitor: elicitor, secrets: secrets, initializeMeta: initializeMeta,
  );
}

/// Pairs this browser's Noise key with the machine waiting at [url] (`canoa pair --method noise`) by the
/// [pin] it shows, and answers that machine's id, to pin under Noise.
Future<String> pairBrowserAcp(Uri url, String pin, {Duration timeout = const Duration(seconds: 10)}) async {
  final why = await browserMethodUnavailable(PeerMethod.noise);
  if (why != null) throw MethodUnavailable(PeerMethod.noise, why);
  final source = await connectSystemChannel(
    chatEndpoints(webSocket: url.toString(), preferWebTransport: false),
    timeout: timeout,
  );
  return pairBrowserByPin(StagedChannel(source), pin);
}

/// The shape of [connectBrowserAcp], for a caller that lets another connection stand in for it.
typedef ConnectEndpoint = Future<VerifiedAgent> Function(
  WebEndpoints endpoints, {
  required String pinnedPeerId,
  required PeerMethod method,
  Duration timeout,
  AgentDecider? decider,
  AgentElicitor? elicitor,
  AgentSecrets? secrets,
  Map<String, Object?> initializeMeta,
});
