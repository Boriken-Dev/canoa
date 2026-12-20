import 'dart:typed_data';

import 'package:canoa_native/canoa_native.dart';

import 'peer_proof.dart';
import 'web/peer_session.dart' show PeerFailure;

/// The desktop app's peer bridge: the Noise key of its home (`identity-noise`, the key a host of that home proves with) and the
/// proof, pairing and sealing, all run by the host library over byte buffers. Dart opens the connection and carries every byte.
///
/// Only Noise is run here; a WebCrypto proof is the browser's method and is never tried instead.
final class NativePeerBridge implements PeerBridge {
  /// [open] loads the host library, once and when first needed. [home] names the home whose key this is; null is this user's.
  NativePeerBridge(this._open, {this.home});

  final CanoaNative Function() _open;
  final String? home;
  CanoaNative? _native;
  int? _key;

  /// Runs started by [pair], by handle: the rest are proofs.
  final _pairings = <int>{};

  CanoaNative get _library => _native ??= _open();

  // A key that could not be opened is asked for again on the next call.
  int get _keyHandle => _key ??= _library.peerKey(home: home);

  @override
  Future<String?> unreachable(PeerMethod method) async {
    if (method == PeerMethod.webcrypto) return 'this app proves with its Noise key; WebCrypto is the browser\'s method';
    try {
      _keyHandle;
      return null;
    } on Object catch (error) {
      return 'the peer key of this computer could not be opened: $error';
    }
  }

  Future<void> _reachable(PeerMethod method) async {
    final why = await unreachable(method);
    if (why != null) throw MethodUnavailable(method, why);
  }

  @override
  Future<String> localId(PeerMethod method) async {
    await _reachable(method);
    return _library.peerId(_keyHandle);
  }

  @override
  Future<({Uint8List spki, Future<Uint8List> Function(Uint8List point) agree})> noiseAgreement(Uint8List hostSpki) async {
    await _reachable(PeerMethod.noise);
    // An X25519 SubjectPublicKeyInfo is its 12-byte header and the 32-byte point.
    if (hostSpki.length != 44) throw ArgumentError.value(hostSpki.length, 'hostSpki', 'Not an X25519 SubjectPublicKeyInfo');
    final host = Uint8List.fromList(hostSpki.sublist(12));
    final key = _keyHandle;
    return (
      spki: _library.peerSpki(key),
      agree: (point) async {
        if (point.length != host.length || !_same(point, host)) {
          throw ArgumentError('The key agrees only with the host that proved it');
        }
        return _library.peerAgree(key, point);
      },
    );
  }

  @override
  Future<String> begin(PeerMethod method, String expectedPeerId) async {
    await _reachable(method);
    return _library.peerProve(_keyHandle, expectedPeerId).toString();
  }

  @override
  Future<String> pair(String pin) async {
    await _reachable(PeerMethod.noise);
    final run = _library.peerPair(_keyHandle, pin);
    _pairings.add(run);
    return run.toString();
  }

  /// Everything the run has queued to send, in order.
  List<Uint8List> _drain(int run) => [
    for (var message = _library.peerTake(run); message != null; message = _library.peerTake(run)) message,
  ];

  @override
  Future<PeerStep> step(String token, Uint8List? received) async {
    final run = int.parse(token);
    final pairing = _pairings.contains(run);
    final status = _library.peerStep(run, received);
    final send = _drain(run);
    if (status == statusRefused) {
      final why = _library.peerFailure(run) ?? 'The peer was refused';
      // A refused pairing still tells the host so; a refused proof has nothing the host needs.
      if (pairing) return PeerStep(send: send, failure: why);
      throw PeerFailure(why);
    }
    final peerId = _library.peerProved(run);
    if (peerId == null) return PeerStep(send: send);
    if (pairing) return PeerStep(send: send, peerId: peerId);
    final session = _library.peerSession(run);
    if (session == null) throw const PeerFailure('A proof ended with no session');
    return PeerStep(send: send, peerId: peerId, peerKey: session.spki, session: session.session.toString());
  }

  @override
  void abort(String token) {
    final run = int.parse(token);
    _pairings.remove(run);
    _library.peerFree(run);
  }

  // Calls take their place in the session in call order, so the caller makes them in order.
  @override
  Future<Uint8List> seal(String session, Uint8List message) async => _library.peerSeal(int.parse(session), message);

  @override
  Future<Uint8List?> open(String session, Uint8List record) async => _library.peerOpen(int.parse(session), record);

  @override
  Future<Uint8List> closeRecord(String session) async => _library.peerClose(int.parse(session));

  @override
  void closeSession(String session) => _library.peerFree(int.parse(session));
}

bool _same(Uint8List a, Uint8List b) {
  var difference = 0;
  for (var index = 0; index < a.length; index++) {
    difference |= a[index] ^ b[index];
  }
  return difference == 0;
}
