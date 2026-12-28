import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' show ChatLookOf;
import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../roles/role_control.dart';
import '../session_store.dart';
import '../theme/canoa_mark.dart';
import 'composer.dart';
import 'host_picker.dart';

/// A session before its first message: the mark, Chat or Workspace and, for a workspace, the folder it works in, and the composer
/// in the middle, whose row holds the source, Local or Worktree and the agent's choices. Nothing has started; sending starts it.
class NewSessionView extends StatelessWidget {
  const NewSessionView({super.key, required this.store, required this.session, required this.kit, required this.composer, this.simple = false});

  /// Whether it is the chat-only app's: the mark and the composer, with no Chat or Workspace, host, folder or role to choose. The
  /// folder is the pane's own.
  final bool simple;

  final SessionStore store;
  final ChatSession session;
  final ComposerKit kit;

  /// The composer, built by the conversation that owns its text.
  final Widget composer;

  /// How many recent folders are offered as rows; the folder menu keeps the rest.
  static const recentShown = 5;

  Future<void> _open(BuildContext context, {bool system = false}) async {
    final folder = system
        ? await kit.nativeFolder?.call(context)
        : await (kit.browseFolder?.call(context, session) ?? kit.pickFolder?.call(context));
    if (folder != null) store.updateDraft(session, cwd: folder);
  }

  Future<void> _chooseHost(BuildContext context) async {
    final picked = await pickHost(context, kit.hosts, chosen: session.host, canAdd: kit.addHost != null, canManage: kit.manageHosts != null);
    switch (picked) {
      case HostChosen(:final name):
        if (name != session.host) kit.chooseHost?.call(session, name);
      case HostAdd():
        await kit.addHost?.call();
      case HostManage():
        kit.manageHosts?.call();
      case null:
        break;
    }
  }

  @override
  Widget build(BuildContext context) {
    final look = context.chatLook;
    final theme = Theme.of(context);
    final cwd = session.cwd;
    // Where a chat works is Canoa's to make, so the view never shows it; a build that cannot make it has workspaces only.
    final canChat = kit.scratchFolder != null;
    final chat = simple || (canChat && session.kind == SessionKind.chat);
    final recentFolders = kit.recentFor(session);
    final folders = {?cwd, ...recentFolders}.toList();
    final draft = session.status == SessionStatus.draft;
    final recent = draft && !chat && !simple ?recentFolders.take(recentShown).toList() : const <String>[];
    final unchecked = cwd != null && (kit.pathUnchecked?.call(session) ?? false);
    final choice = kit.hosts.where((host) => host.name == session.host).firstOrNull;
    final hostChip = simple || kit.hosts.isEmpty || kit.chooseHost == null
        ? null
        : InkWell(
            key: const Key('new-session-host'),
            borderRadius: BorderRadius.circular(look.radius),
            onTap: draft ? () => unawaited(_chooseHost(context)) : null,
            child: Container(
              padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
              decoration: BoxDecoration(
                border: Border.all(color: look.muted.withValues(alpha: 0.35)),
                borderRadius: BorderRadius.circular(look.radius),
              ),
              child: Row(mainAxisSize: MainAxisSize.min, children: [
                Icon(Icons.dns_outlined, size: 18, color: look.muted),
                const SizedBox(width: 8),
                Flexible(child: Text(choice?.label ?? session.host ?? kit.hosts.first.label, overflow: TextOverflow.ellipsis, maxLines: 1)),
                Icon(Icons.expand_more, size: 18, color: look.muted),
              ]),
            ),
          );
    final notices = session.messages.where((message) => message.role == MessageRole.notice).toList();
    final folder = PopupMenuButton<String>(
      key: const Key('new-session-folder'),
      tooltip: 'The workspace it works in',
      enabled: session.status == SessionStatus.draft,
      onSelected: (chosen) => chosen.isEmpty
          ? unawaited(_open(context))
          : chosen == '\u0000system'
              ? unawaited(_open(context, system: true))
              : store.updateDraft(session, cwd: chosen),
      itemBuilder: (context) => [
        for (final each in folders)
          CheckedPopupMenuItem(value: each, checked: each == cwd, child: Text(each, overflow: TextOverflow.ellipsis)),
        if (folders.isNotEmpty) const PopupMenuDivider(),
        PopupMenuItem(
          key: const Key('new-session-browse'),
          value: '',
          enabled: kit.browseFolder != null || kit.pickFolder != null,
          child: const Text('Open workspace…'),
        ),
        if (kit.nativeFolder != null && session.host == null)
          const PopupMenuItem(key: Key('new-session-native'), value: '\u0000system', child: Text('System folder dialog…')),
      ],
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
        decoration: BoxDecoration(
          border: Border.all(color: look.muted.withValues(alpha: 0.35)),
          borderRadius: BorderRadius.circular(look.radius),
        ),
        child: Row(mainAxisSize: MainAxisSize.min, children: [
          Icon(Icons.folder_outlined, size: 18, color: look.muted),
          const SizedBox(width: 8),
          Flexible(child: Text(cwd ?? 'Choose a workspace', overflow: TextOverflow.ellipsis, maxLines: 1)),
          if (unchecked) ...[
            const SizedBox(width: 6),
            Text('not checked', key: const Key('new-session-unchecked'), style: TextStyle(color: look.muted, fontSize: 12)),
          ],
          Icon(Icons.expand_more, size: 18, color: look.muted),
        ]),
      ),
    );
    final kind = simple || !canChat
        ? null
        : SegmentedButton<SessionKind>(
            key: const Key('new-session-kind'),
            showSelectedIcon: false,
            segments: const [
              ButtonSegment(value: SessionKind.chat, icon: Icon(Icons.chat_bubble_outline, size: 18), label: Text('Chat')),
              ButtonSegment(value: SessionKind.workspace, icon: Icon(Icons.folder_outlined, size: 18), label: Text('Workspace')),
            ],
            selected: {session.kind},
            onSelectionChanged: draft ? (chosen) => store.updateDraft(session, kind: chosen.first) : null,
          );
    return LayoutBuilder(builder: (context, constraints) => SingleChildScrollView(
      padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 24),
      child: ConstrainedBox(
        constraints: BoxConstraints(minHeight: constraints.maxHeight - 48),
        child: Center(
          child: ConstrainedBox(
            constraints: BoxConstraints(maxWidth: look.messageWidth + 100),
            child: Column(mainAxisSize: MainAxisSize.min, children: [
              CanoaMark(size: 56, color: look.accent),
              const SizedBox(height: 16),
              Text('What should we work on?', textAlign: TextAlign.center, style: theme.textTheme.headlineSmall),
              const SizedBox(height: 14),
              ?kind,
              if (hostChip != null || !chat) ...[
                if (kind != null) const SizedBox(height: 10),
                Wrap(spacing: 8, runSpacing: 8, alignment: WrapAlignment.center, children: [?hostChip, if (!chat) folder]),
              ],
              if (!simple && kit.roles != null && draft) ...[
                const SizedBox(height: 10),
                RoleControl(store: store, session: session, roles: kit.roles!, sources: kit.sourcesFor(session)),
              ],
              const SizedBox(height: 20),
              composer,
              if (draft) _RecentFolders(
                folders: recent,
                chosen: cwd,
                onChoose: (path) => store.updateDraft(session, cwd: path),
              ),
              for (final notice in notices)
                Padding(
                  padding: const EdgeInsets.only(top: 10),
                  child: Text(notice.text, textAlign: TextAlign.center,
                      style: TextStyle(color: notice.text.startsWith('Not started') ? theme.colorScheme.error : look.muted)),
                ),
            ]),
          ),
        ),
      ),
    ));
  }
}

/// The folders sessions worked in, newest first, one click each, and the quick actions beside them.
class _RecentFolders extends StatelessWidget {
  const _RecentFolders({required this.folders, required this.chosen, required this.onChoose});

  final List<String> folders;
  final String? chosen;
  final void Function(String folder) onChoose;

  /// The last part of [path], and the rest of it.
  static (String, String) _split(String path) {
    final trimmed = path.length > 1 ? path.replaceAll(RegExp(r'[\/]+$'), '') : path;
    final cut = trimmed.lastIndexOf(RegExp(r'[\/]'));
    if (cut < 0 || cut == trimmed.length - 1) return (trimmed, '');
    return (trimmed.substring(cut + 1), trimmed.substring(0, cut));
  }

  @override
  Widget build(BuildContext context) {
    final look = context.chatLook;
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.only(top: 18),
      child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        if (folders.isNotEmpty) ...[
          Padding(
            padding: const EdgeInsets.only(left: 12, bottom: 4),
            child: Text('RECENT WORKSPACES', style: theme.textTheme.labelSmall?.copyWith(color: look.muted, letterSpacing: 1.2)),
          ),
          for (final folder in folders)
            Builder(builder: (context) {
              final (name, parent) = _split(folder);
              final selected = folder == chosen;
              return InkWell(
                key: ValueKey('recent-folder $folder'),
                borderRadius: BorderRadius.circular(look.radius),
                onTap: () => onChoose(folder),
                child: Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
                  child: Row(children: [
                    Icon(selected ? Icons.folder : Icons.folder_outlined, size: 18, color: selected ? look.accent : look.muted),
                    const SizedBox(width: 10),
                    Flexible(child: Text(name, overflow: TextOverflow.ellipsis, maxLines: 1, style: const TextStyle(fontWeight: FontWeight.w600))),
                    const SizedBox(width: 10),
                    Expanded(child: Text(parent, overflow: TextOverflow.ellipsis, maxLines: 1, style: TextStyle(color: look.muted))),
                    if (selected) Icon(Icons.check, size: 16, color: look.accent),
                  ]),
                ),
              );
            }),
        ],
      ]),
    );
  }
}
