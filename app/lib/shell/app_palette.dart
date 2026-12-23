import 'dart:async';

import 'package:caney/shell.dart' show CommandItem, showCommandPalette;
import 'package:material_ui/material_ui.dart';

import '../acp/client.dart' show AcpSessionInfo;
import '../chat/agent_events.dart' show AgentCommandInfo;
import '../chat/context_pill.dart' show compactPrompt;
import '../chat/conversation_tools.dart';
import '../chat/delegate_dialog.dart';
import '../chat/delegation_setup_dialog.dart';
import '../chat/inspector.dart' show changeTotals;
import '../brand.dart';
import '../chat/palette.dart';
import '../ledger/session_ledger.dart';
import '../popout/item_windows.dart';
import '../popout/popout_hub.dart';
import '../rail/session_groups.dart';
import '../session_store.dart';
import '../workspace/open_in.dart' show WorkspaceContext, workspaceOpener;
import '../workspace/open_in_ui.dart';

/// What the conversation shown offers the keyboard and the palette, set by it while it is shown.
final class ConversationHandle {
  Object? owner;
  VoidCallback? focusComposer, showChanges, find;

  /// Find in, copy and export the conversation shown; set by it.
  List<ConversationTool> Function()? tools;
  ValueChanged<String>? insert;

  /// Ends a conversation as the app does, asking after its worktree; set by the app.
  Future<void> Function(ChatSession)? close;

  /// The sources a session can move to, by name and as shown, and the move itself; set by the app.
  Map<String, String> Function(ChatSession)? moveTargets;
  Future<void> Function(BuildContext, ChatSession)? move;

  /// Whether a conversation can go back to before one of its messages, and the going back, with an edited message sent after it or
  /// not; set by the app.
  bool Function(ChatSession)? canRewind;
  Future<bool> Function(ChatSession, int turn, String text)? rewind;
  Future<bool> Function(ChatSession, int turn, String text, String edited)? resend;

  /// The sessions the host brought in for a session's source, for Earlier conversations, whether it has any to list, and the
  /// showing of one; set by the app.
  bool Function(ChatSession)? canListImported;
  Future<List<AcpSessionInfo>> Function(ChatSession)? imported;
  Future<void> Function(ChatSession, AcpSessionInfo)? showImported;

  /// The conversations shown in a window of their own; set by the app.
  PopoutHub? popout;

  /// Where a file's viewer or a terminal opens in a window of its own; set by the app.
  ItemWindows? windows;
}

List<CommandItem> _closedLedgerItems(
  SessionStore store,
  SessionLedger? ledger,
  Future<void> Function(LedgerEntry)? onReopen,
) {
  if (ledger == null || onReopen == null) return const [];
  final open = {
    for (final session in store.sessions)
      if (session.peerId != null && session.remoteSessionId != null) (session.peerId!, session.remoteSessionId!),
  };
  return [
    for (final entry in ledger.entries)
      if (!open.contains((entry.peerId, entry.sessionId)))
        CommandItem(
          label: entry.title ?? 'Earlier conversation',
          run: () => unawaited(onReopen(entry)),
          detail: '${entry.harness.isEmpty ? entry.entry : entry.harness} · Earlier conversation',
          icon: Icons.history,
        ),
  ];
}

/// Opens the command palette (or only open and earlier conversations when [sessionsOnly] is true).
Future<void> showAppPalette(
  BuildContext context, {
  required SessionStore store,
  required ValueNotifier<SessionGrouping> grouping,
  required ConversationHandle conversation,
  required VoidCallback onNewSession,
  required VoidCallback onSettings,
  required VoidCallback onStop,
  VoidCallback? onHosts,
  VoidCallback? onLoadout,
  VoidCallback? onLoadouts,
  Future<void> Function(LedgerEntry)? onReopen,
  Map<String, String> shortcutOverrides = const {},
  bool chatOnly = false,
  bool sessionsOnly = false,
}) {
  final session = store.selected;
  final earlier = _closedLedgerItems(store, store.ledger, onReopen);
  return showCommandPalette(
    context,
      items: sessionsOnly
          ? [
              for (final other in listOrder(store.listed, grouping.value))
                CommandItem(label: 'Go to ${other.title}', run: () => store.select(other.id), detail: other.agent, icon: Icons.chat_bubble_outline),
              ...earlier,
            ]
          : [
              CommandItem(label: 'New session', run: onNewSession, icon: Icons.add_comment_outlined),
              for (final (label, icon, run) in conversation.tools?.call() ?? const <ConversationTool>[]) CommandItem(label: label, run: run, icon: icon),
              if (session != null && !session.isDraft && compactPrompt(session) != null)
                CommandItem(label: 'Compact context', run: () => unawaited(store.sendText(compactPrompt(session)!)), icon: Icons.compress),
              if (!chatOnly && session != null && conversation.showChanges != null && (changeTotals(session) != null))
                CommandItem(label: 'Show the changes', run: conversation.showChanges!, icon: Icons.difference_outlined),
              if (session?.status == SessionStatus.working) CommandItem(label: 'Stop the turn', run: onStop, icon: Icons.stop_circle_outlined),
              if (session != null && store.canDelegate(session))
                CommandItem(
                  label: 'Delegate task',
                  run: () => unawaited(showDelegateDialog(context, store, session)),
                  detail: 'Hand a task to another agent, model or host',
                  icon: Icons.account_tree_outlined,
                ),
              if (session != null && store.canDelegate(session))
                CommandItem(
                  label: 'Delegation setup',
                  run: () => unawaited(openDelegationSetup(context, store, session)),
                  detail: 'Which agents this conversation may delegate to, and what it may attach',
                  icon: Icons.tune,
                ),
              if (!chatOnly && session != null)
                if (workspaceOpener.workspaceOf(place: session.place, cwd: session.cwd, endpoint: session.endpoint, peerId: session.peerId).target case final target?)
                  for (final action in workspaceOpener.actionsFor(WorkspaceContext.palette, target))
                    CommandItem(
                      label: action.label,
                      run: () => unawaited(runWorkspaceAction(context, action, target)),
                      detail: target.path,
                      icon: action.icon,
                    ),
              if (chatOnly)
                CommandItem(label: 'Open in ${Brand.name}', run: onSettings, detail: 'Workspaces, terminal, files and Settings', icon: Icons.open_in_new)
              else ...[
                CommandItem(label: 'Settings', run: onSettings, icon: Icons.settings_outlined),
                if (onLoadouts != null) CommandItem(label: 'Loadouts', run: onLoadouts, icon: Icons.inventory_2_outlined),
                if (onLoadout != null) CommandItem(label: 'Store', run: onLoadout, icon: Icons.storefront_outlined),
                if (onHosts != null) CommandItem(label: 'Hosts', run: onHosts, detail: 'Local, saved connections and Hosting', icon: Icons.lan_outlined),
              ],
              CommandItem(label: 'Keyboard shortcuts', run: () => unawaited(showShortcutHelp(context, overrides: shortcutOverrides)), icon: Icons.keyboard_outlined),
              for (final other in store.listed)
                if (other.id != store.selectedId)
                  CommandItem(label: 'Go to ${other.title}', run: () => store.select(other.id), detail: other.agent, icon: Icons.chat_bubble_outline),
              ...earlier,
              for (final command in session?.commands ?? const <AgentCommandInfo>[])
                CommandItem(
                  label: '/${command.name}',
                  run: () => conversation.insert?.call('/${command.name} '),
                  detail: command.description.isEmpty ? 'A command of the agent\'s' : command.description,
                  icon: Icons.terminal,
                ),
              CommandItem(
                label: 'Open in browser',
                run: () => unawaited(askToOpenInBrowser(context, workspaceOpener)),
                detail: 'A web address, in the system browser',
                icon: Icons.open_in_browser,
              ),
            ],
  );
}
