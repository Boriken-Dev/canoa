// The Canoa on this computer's control channel, reached through the extension's service worker: the worker proves the host's key
// and the page never holds a link of its own. The session list the panel keeps is the host's.
import 'dart:async';
import 'dart:convert';

import '../desktop/control_client.dart' show LinkEnded;
import '../desktop/host_control.dart';
import '../desktop/host_tool.dart';
import 'local_host.dart';

/// A [HostLink] that answers each control request by asking the worker to run it: the control channel's JSON-RPC lines in,
/// its answers out. A refusal of the host is its error object, with its code; a failure of the worker is an error with `-32000`.
///
/// `asks/watch` (and `notify/subscribe`) outlive their answer: the worker holds a link for them, whose pushes come out here, and
/// this link ends when that one does.
final class BridgeControlLink implements HostLink {
  BridgeControlLink(this._bridge);

  final LocalHostBridge _bridge;
  final _messages = StreamController<String>();
  bool _closed = false;
  Future<void>? _subscribing;
  StreamSubscription<String>? _pushes;

  Future<void> _subscribe(LocalHostPushes worker, String? language) async {
    final Stream<String> pushes;
    try {
      pushes = await worker.watch(language);
    } on Object {
      _subscribing = null;
      rethrow;
    }
    if (_closed) return pushes.listen(null).cancel();
    _pushes = pushes.listen((line) {
      if (!_closed) _messages.add(line);
    }, onDone: () => unawaited(close()));
  }

  @override
  Stream<String> get messages => _messages.stream;

  @override
  Future<void> send(String message) async {
    if (_closed) throw LinkEnded();
    final request = jsonDecode(message) as Map<String, Object?>;
    final id = request['id'];
    unawaited(() async {
      Map<String, Object?> answer;
      try {
        final params = (request['params'] as Map?)?.cast<String, Object?>() ?? const <String, Object?>{};
        final Object? result;
        if (_bridge case final LocalHostPushes worker when request['method'] == 'asks/watch' || request['method'] == 'notify/subscribe') {
          await (_subscribing ??= _subscribe(worker, params['language'] as String?));
          result = const <String, Object?>{};
        } else {
          result = await _bridge.control('${request['method']}', params);
        }
        answer = {'jsonrpc': '2.0', 'id': id, 'result': result};
      } on LocalHostRefused catch (refused) {
        answer = {
          'jsonrpc': '2.0',
          'id': id,
          'error': {'code': refused.code, 'message': refused.message},
        };
      } on Object catch (error) {
        answer = {
          'jsonrpc': '2.0',
          'id': id,
          'error': {'code': -32000, 'message': '$error'.replaceFirst('Exception: ', '')},
        };
      }
      if (!_closed) _messages.add(jsonEncode(answer));
    }());
  }

  @override
  Future<void> close() async {
    if (_closed) return;
    _closed = true;
    unawaited(_pushes?.cancel());
    await _messages.close();
  }
}

/// The control channel of the Canoa on this computer, as the panel uses any host's.
HostControl localHostControl(LocalHostBridge bridge) => HostControl.dialing(() async => BridgeControlLink(bridge));
