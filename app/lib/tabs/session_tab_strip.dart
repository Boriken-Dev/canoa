import 'package:caney/shell.dart' show ShellMenuItem, ShellTab, TabMark, TabStrip;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' show ChatLookOf;
import 'package:material_ui/material_ui.dart';

import '../l10n/app_text.dart';
import '../rail/session_groups.dart' show RowState, rowStateOf;
import '../session_store.dart';

/// One entry of a tab's menu.
final class TabAction {
  const TabAction(this.key, this.label, this.icon, this.run);

  final Key key;
  final String label;
  final IconData icon;
  final VoidCallback run;
}

/// The tabs of one window: caney's strip with a title and a state mark for each session, the one shown marked, and a way to close,
/// reorder, rename and move each. It holds nothing: which tabs there are, and in what order, is [sessions].
class SessionTabStrip extends StatelessWidget {
  const SessionTabStrip({
    super.key,
    required this.sessions,
    required this.current,
    required this.onSelect,
    required this.onReorder,
    required this.actions,
    this.onClose,
    this.onRename,
  });

  final List<ChatSession> sessions;

  /// The id of the session the window shows.
  final String? current;
  final ValueChanged<ChatSession> onSelect;

  /// Called with a tab's index and the index it takes once it has left its own place.
  final void Function(int from, int to) onReorder;

  /// What a tab's menu offers besides closing, moving and renaming.
  final List<TabAction> Function(ChatSession session) actions;

  /// Closes a tab; null where this window must keep the one it has, which leaves out the button and the menu's entry.
  final ValueChanged<ChatSession>? onClose;

  /// Names a session as the person typed in its tab.
  final void Function(ChatSession session, String title)? onRename;

  /// How a state shows on a tab, and how urgent it is where there is no room for the tab: what needs the person first.
  static TabMark? markOf(BuildContext context, RowState state) {
    final scheme = Theme.of(context).colorScheme;
    final muted = context.chatLook.muted;
    final (IconData?, Color)? mark = switch (state) {
      RowState.needsYou => (Icons.front_hand_outlined, scheme.error),
      RowState.working || RowState.starting => (Icons.autorenew, scheme.primary),
      RowState.waiting => (Icons.hourglass_top, muted),
      RowState.failed => (Icons.error_outline, scheme.error),
      RowState.done => (null, scheme.primary),
      RowState.offline => (Icons.cloud_off_outlined, muted),
      _ => null,
    };
    if (mark == null) return null;
    return TabMark(label: state.word(AppText.of(context)), icon: mark.$1, color: mark.$2, urgency: RowState.values.length - state.index);
  }

  @override
  Widget build(BuildContext context) {
    ChatSession? find(String id) => sessions.where((each) => each.id == id).firstOrNull;
    // A drag across the strip selects no tab's words.
    return SelectionContainer.disabled(
      child: TabStrip(
      key: const Key('session-tabs'),
      label: context.t('tab.strip'),
      tabs: [
        for (final session in sessions)
          ShellTab(id: session.id, label: session.title, mark: markOf(context, rowStateOf(session)), closable: onClose != null),
      ],
      selected: current,
      onSelect: (id) => switch (find(id)) {
        final session? => onSelect(session),
        null => null,
      },
      onClose: onClose == null
          ? null
          : (id) {
              if (find(id) case final session?) onClose!(session);
            },
      onMove: (id, index) {
        final from = sessions.indexWhere((each) => each.id == id);
        if (from >= 0) onReorder(from, index);
      },
      onRename: onRename == null
          ? null
          : (id, title) {
              if (find(id) case final session?) onRename!(session, title);
            },
      menu: (id) => [
        if (find(id) case final session?)
          for (final action in actions(session)) ShellMenuItem(label: action.label, icon: action.icon, onPressed: action.run),
      ],
    ));
  }
}
