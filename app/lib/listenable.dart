import 'package:coqui_acp_chat/coqui_acp_chat.dart' show ChatNotifier;
import 'package:flutter/foundation.dart';

/// A [ChatNotifier], which is how a model without Flutter tells of a change, as the [Listenable] widgets watch.
extension ChatListenable on ChatNotifier {
  /// The same object each time, so a widget rebuilt with it stays subscribed.
  Listenable get listenable => _listenables[this] ??= _Listenable(this);
}

final _listenables = Expando<Listenable>();

final class _Listenable implements Listenable {
  const _Listenable(this.source);

  final ChatNotifier source;

  @override
  void addListener(VoidCallback listener) => source.addListener(listener);

  @override
  void removeListener(VoidCallback listener) => source.removeListener(listener);
}
