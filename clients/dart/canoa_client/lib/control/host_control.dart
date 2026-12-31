import 'dart:async';

import 'package:coqui_transport_web/coqui_transport_web.dart' show TransportProtocolFailure, TransportUnavailable;
import 'package:meta/meta.dart' show visibleForTesting;

import 'control_client.dart';
import 'host_link.dart';

/// Opens a link to the control channel of a host the program starts itself. With [wait] false it gives up at once when the
/// host is not up; [closed] says whether the [HostControl] asking has been closed meanwhile.
typedef ControlLinkOpener = Future<HostLink> Function({required bool wait, required bool Function() closed});

/// One link to the host's control channel, shared by whatever needs it and opened again when the host has been started anew.
final class HostControl {
  /// The control channel of a host the program runs: [_start] opens a link once that host is up.
  HostControl(ControlLinkOpener this._start, {this.wait = const Duration(seconds: 20)}) : _dial = null;

  /// The control channel of a host reached over the network, as a web page reaches the one that served it: [dial] opens a link,
  /// proving the host's key first. The host is taken to be up; a link that cannot be had fails the request.
  HostControl.dialing(Future<HostLink> Function() this._dial, {this.wait = const Duration(seconds: 20)}) : _start = null;

  final ControlLinkOpener? _start;
  final Future<HostLink> Function()? _dial;

  /// The language the person reads, which the links made from now on ask the host to answer descriptions in.
  String Function()? language;

  /// How long the host has to be up before a request gives up.
  final Duration wait;

  /// How long to wait before each new try at a link the host ended, the last repeated, and how many tries in all.
  static const retryAfter = [Duration(milliseconds: 500), Duration(seconds: 1), Duration(seconds: 2), Duration(seconds: 4), Duration(seconds: 8), Duration(seconds: 15)];
  static const retries = 20;

  ControlClient? _client;
  Future<ControlClient>? _opening;
  bool _waits = true;
  bool _closed = false;
  bool _had = false;
  Timer? _retry;
  final _again = StreamController<void>.broadcast();

  /// Fires each time a link is made after an earlier one ended: the host started again or the connection came back, so what was
  /// read from it before (accounts, grants, limits) may have changed. While something listens, a link the host ended is tried
  /// again with growing pauses, so a page that is only waiting still hears.
  Stream<void> get reconnected => _again.stream;

  Future<ControlClient> _connect() => _opening ??= (() async {
    final client = _client = await open(wait: _waits);
    _watch(client);
    if (_had && !_closed) _again.add(null);
    _had = true;
    return client;
  })().whenComplete(() => _opening = null);

  void _watch(ControlClient client) {
    unawaited(client.ended.then((_) {
      if (_closed || !identical(_client, client)) return;
      _client = null;
      if (_again.hasListener) _tryAgain(0);
    }));
  }

  void _tryAgain(int attempt) {
    if (_closed || attempt >= retries || _client != null || _opening != null) return;
    _retry?.cancel();
    _retry = Timer(retryAfter[attempt < retryAfter.length ? attempt : retryAfter.length - 1], () async {
      try {
        await ready(wait: false);
      } on Object {
        _tryAgain(attempt + 1);
      }
    });
  }

  /// Says that the host was just asked to restart, so that a link a request needs is dialled again, for [within], while the host
  /// starts, rather than failing the request at the first dial that times out. A host that listens through a portal takes longer to
  /// answer than one dial waits for: the portal holds the connection until the host it starts is up.
  void expectRestart([Duration within = const Duration(seconds: 90)]) {
    _restartUntil = DateTime.now().add(within);
  }

  DateTime? _restartUntil;

  /// How long to pause between dials while a restart is expected.
  @visibleForTesting
  static Duration dialPause = const Duration(seconds: 1);

  /// A link of its own, which the caller closes: closing it ends what the host is doing for it, such as an install.
  Future<ControlClient> open({bool wait = true}) async {
    final dial = _dial;
    if (dial != null) {
      while (true) {
        try {
          final link = await dial().timeout(this.wait);
          _restartUntil = null;
          return ControlClient(link, language: language);
        } on Object catch (error) {
          final until = _restartUntil;
          if (until == null || !DateTime.now().isBefore(until)) {
            // The host answered once, so not reaching it now is the link lost, whatever the transport calls it. A refusal keeps its words.
            if (_had && (error is TimeoutException || error is TransportUnavailable || error is TransportProtocolFailure)) throw LinkEnded();
            rethrow;
          }
          await Future<void>.delayed(dialPause);
        }
      }
    }
    if (_closed) throw StateError('the host is closed');
    return ControlClient(await _start!(wait: wait, closed: () => _closed), language: language);
  }

  /// A client whose link is up.
  Future<ControlClient> ready({bool wait = true}) async {
    final client = _client;
    // A link ends with the host, which the app may start again.
    if (client != null && !client.over) return client;
    _client = null;
    _waits = wait;
    return _connect();
  }

  Future<void> close() async {
    _closed = true;
    _retry?.cancel();
    final client = _client;
    unawaited(_again.close());
    await client?.close();
  }
}
