import 'dart:async';

import 'package:caney/caney.dart' show WindowLink;
import 'package:coqui_acp_chat/experimental.dart' show ChatViewLink;

/// A [ChatViewLink] over caney's [WindowLink], which is what the page that opened a window and the window reach each other by. What
/// the other end sent before anyone listened is kept for the first listener.
final class WindowViewLink implements ChatViewLink {
  WindowViewLink(this._link) {
    _heard = _link.messages.listen(_incoming.add, onDone: () => unawaited(_incoming.close()));
  }

  final WindowLink _link;
  final _incoming = StreamController<Map<String, Object?>>();
  late final StreamSubscription<Map<String, Object?>> _heard;
  var _closed = false;

  @override
  Stream<Map<String, Object?>> get messages => _incoming.stream;

  @override
  bool get isClosed => _closed;

  @override
  void send(Map<String, Object?> message) {
    if (!_closed) _link.send(message);
  }

  @override
  Future<void> close() async {
    if (_closed) return;
    _closed = true;
    await _heard.cancel();
    await _link.close();
    // Nobody may be listening, and the end of a stream nobody listens to is never delivered: closing is not waited for.
    unawaited(_incoming.close());
  }
}
