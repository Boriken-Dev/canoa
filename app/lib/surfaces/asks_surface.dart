import 'package:material_ui/material_ui.dart';

import '../asks/asks_feature.dart';
import '../asks/asks_view.dart';
import '../l10n/app_text.dart';
import '../listenable.dart';
import '../session_store.dart';
import '../shell/surface.dart';

/// What this conversation's agent left for the person, beside the conversation: the list of the "For you" section, narrowed to it.
class AsksSurface extends WorkSurface {
  const AsksSurface(this.feature);

  /// The asks of the app's host; null where the app has none or may not read them.
  final AsksFeature? Function() feature;

  static const surfaceId = 'asks';

  @override
  String get id => surfaceId;
  @override
  String get title => AppText.current('asks.title');
  @override
  IconData get icon => Icons.inbox_outlined;
  @override
  List<SurfaceSlot> get placements => const [SurfaceSlot.right, SurfaceSlot.bottom];

  @override
  bool available(ChatSession session) {
    final remote = session.remoteSessionId;
    return remote != null && (feature()?.model.has(remote) ?? false);
  }

  @override
  String? badge(ChatSession session, SurfaceController controller) {
    final remote = session.remoteSessionId;
    final due = remote == null ? 0 : feature()?.model.dueCount(remote) ?? 0;
    return due > 0 ? '$due' : null;
  }

  @override
  Listenable? badgeChanged(ChatSession session, SurfaceController controller) => feature()?.model.listenable;

  @override
  Widget build(BuildContext context, ChatSession session, SurfaceController controller) {
    final asks = feature();
    final remote = session.remoteSessionId;
    return asks == null || remote == null ? const SizedBox.shrink() : AsksView(key: ValueKey(remote), feature: asks, session: remote);
  }
}
