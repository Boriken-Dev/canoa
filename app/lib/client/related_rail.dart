import 'package:caney/shell.dart' show NoticeKind, ShellNotices;
import 'package:canoa_client/asks/ask.dart' show AskGroup;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' show ChatLookOf;
import 'package:material_ui/material_ui.dart';

import '../asks/asks_feature.dart';
import '../assistant/assistant.dart';
import '../brand.dart';
import '../l10n/app_text.dart';
import '../listenable.dart';
import '../ledger/ledger_list.dart';
import '../ledger/running_sessions.dart';
import '../ledger/session_ledger.dart';
import '../rail/session_groups.dart' show rowStateOf;
import '../session_store.dart';
import '../theme/canoa_mark.dart';
import '../theme/look.dart';
import 'related_sessions.dart';
import 'relation.dart';
import 'relation_source.dart';

/// The chat-only app's index: the sessions of what is in front of the client first, then the other open sessions and the earlier
/// ones, and a way to the whole app. In a drawer on a narrow client, which is what a side panel or a task pane is.
class RelatedRail extends StatelessWidget {
  const RelatedRail({
    super.key,
    required this.source,
    required this.store,
    required this.ledger,
    required this.onNew,
    required this.onNewSession,
    required this.onResume,
    this.onOpenFullApp,
    this.running,
    this.onAttach,
    this.startOptions,
    this.assistant,
    this.asks,
    this.onShown,
  });

  /// What agents left for the person, listed where the host has the service and this key may read it; and what is told each time
  /// this index is drawn anew, as a drawer is each time it opens.
  final AsksFeature? asks;
  final VoidCallback? onShown;

  /// The host's assistant, listed first among the conversations when it has one.
  final AssistantController? assistant;

  final RelationSource source;
  final SessionStore store;
  final SessionLedger? ledger;

  /// Starts a session for what is in front.
  final Future<void> Function(Relation relation) onNew;

  /// Starts a session that relates to nothing, which is all there is to start while nothing is in front.
  final VoidCallback onNewSession;
  final Future<void> Function(LedgerEntry entry) onResume;

  /// Opens the whole app; null where the client cannot.
  final VoidCallback? onOpenFullApp;

  /// The sessions the host keeps running for several clients, which the list offers to join below the page's own; and what joins one.
  final RunningSessions? running;
  final Future<void> Function(RunningSession)? onAttach;

  /// What a session started for what is in front starts with, chosen beside its button.
  final Widget? startOptions;

  void _closeDrawer(BuildContext context) {
    if (Scaffold.maybeOf(context)?.isDrawerOpen ?? false) Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) {
    final look = context.chatLook;
    return Material(
      color: context.shellLook.rail,
      child: Column(children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(18, 18, 10, 6),
          child: Align(
            alignment: Alignment.centerLeft,
            child: Row(mainAxisSize: MainAxisSize.min, children: [
              CanoaMark(color: look.accent),
              const SizedBox(width: 10),
              const Text(Brand.name, softWrap: false, style: TextStyle(fontSize: 22, fontWeight: FontWeight.w700)),
            ]),
          ),
        ),
        const Divider(height: 1),
        Expanded(
          child: ListenableBuilder(
            listenable: Listenable.merge([source, store, ?assistant]),
            builder: (context, _) {
              final relation = source.current;
              final others = [for (final session in store.listed) if (relation == null || !relation.relates(session.relation)) session];
              return CustomScrollView(slivers: [
                SliverList.list(children: [
                  _ForYou(asks: asks, onShown: onShown, onChosen: () => _closeDrawer(context)),
                  if ((relation == null || ledger == null) && assistant != null && assistant!.configured)
                    Padding(
                      padding: const EdgeInsets.fromLTRB(16, 4, 16, 0),
                      child: AssistantStartRow(
                        assistant: assistant!,
                        run: (action) async {
                          try {
                            await action();
                          } on Object catch (error) {
                            if (context.mounted) {
                              ShellNotices.maybeOf(context)?.show('$error'.replaceFirst(RegExp(r'^(Bad state|Exception): '), ''), kind: NoticeKind.error);
                            }
                          }
                        },
                        onChosen: () {
                          if (context.mounted) _closeDrawer(context);
                        },
                      ),
                    ),
                  if (relation == null || ledger == null)
                    ListTile(
                      key: const Key('rail-new'),
                      dense: true,
                      leading: const Icon(Icons.add_comment_outlined, size: 20),
                      title: const Text('New conversation'),
                      onTap: () {
                        onNewSession();
                        _closeDrawer(context);
                      },
                    )
                  else
                    RelatedSessions(
                      source: source,
                      ledger: ledger!,
                      store: store,
                      showOpen: true,
                      startOptions: startOptions,
                      assistant: assistant,
                      onChosen: () => _closeDrawer(context),
                      onNew: (relation) async {
                        await onNew(relation);
                        if (context.mounted) _closeDrawer(context);
                      },
                      onResume: (entry) async {
                        await onResume(entry);
                        if (context.mounted) _closeDrawer(context);
                      },
                    ),
                  if (others.isNotEmpty) ...[
                    Padding(
                      padding: const EdgeInsets.fromLTRB(16, 12, 12, 2),
                      child: Text(relation == null ? 'Conversations' : 'Other conversations', style: TextStyle(color: look.muted, fontSize: 12, fontWeight: FontWeight.w600)),
                    ),
                    for (final session in others)
                      ListTile(
                        key: ValueKey('rail-open ${session.id}'),
                        dense: true,
                        selected: session.id == store.selectedId,
                        title: Text(session.title, maxLines: 1, overflow: TextOverflow.ellipsis),
                        subtitle: Text([rowStateOf(session).word(AppText.of(context)), session.agent].join(' · '), maxLines: 1, overflow: TextOverflow.ellipsis),
                        onTap: () {
                          store.select(session.id);
                          _closeDrawer(context);
                        },
                      ),
                  ],
                ]),
                if (ledger != null)
                  LedgerList(
                    ledger: ledger!,
                    store: store,
                    onReopen: onResume,
                    running: running,
                    onAttach: onAttach,
                    where: (entry) => relation == null || !relation.relates(entry.relation),
                  ),
                const SliverToBoxAdapter(child: SizedBox(height: 8)),
              ]);
            },
          ),
        ),
        if (onOpenFullApp != null) ...[
          const Divider(height: 1),
          ListTile(
            key: const Key('open-full-app'),
            dense: true,
            leading: const Icon(Icons.open_in_new, size: 20),
            title: const Text('Open in ${Brand.name}'),
            subtitle: Text('Workspaces, terminal, files and Settings', style: TextStyle(color: look.muted, fontSize: 11)),
            onTap: () {
              onOpenFullApp!();
              _closeDrawer(context);
            },
          ),
        ],
      ]),
    );
  }
}

/// The open asks, as the lists under it are drawn; a row brings its ask up to be answered. Nothing where none waits.
class _ForYou extends StatefulWidget {
  const _ForYou({required this.asks, required this.onShown, required this.onChosen});

  /// Null where the host has no asks, or this key may not read them.
  final AsksFeature? asks;

  /// Told each time the list is drawn anew, as a drawer is each time it opens.
  final VoidCallback? onShown;

  /// Told as a row is pressed, before its ask is brought up.
  final VoidCallback onChosen;

  @override
  State<_ForYou> createState() => _ForYouState();
}

class _ForYouState extends State<_ForYou> {
  @override
  void initState() {
    super.initState();
    // Told after the build it is drawn in: what it does may draw the app again.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) widget.onShown?.call();
    });
  }

  @override
  Widget build(BuildContext context) {
    final feature = widget.asks;
    if (feature == null) return const SizedBox.shrink();
    return ListenableBuilder(listenable: feature.model.listenable, builder: (context, _) => _rows(context, feature));
  }

  Widget _rows(BuildContext context, AsksFeature feature) {
    final model = feature.model;
    final waiting = [for (final ask in model.shown(AskGroup.open)) if (!ask.later(model.now)) ask];
    if (waiting.isEmpty) return const SizedBox.shrink();
    final look = context.chatLook;
    return Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      Padding(
        padding: const EdgeInsets.fromLTRB(16, 8, 12, 2),
        child: Semantics(
          header: true,
          container: true,
          child: Text(context.t('nav.asks'), style: TextStyle(color: look.muted, fontSize: 12, fontWeight: FontWeight.w600)),
        ),
      ),
      for (final ask in waiting)
        // A node of its own: a lone row would otherwise be read as part of the heading above it.
        Semantics(
          container: true,
          child: ListTile(
            key: ValueKey('rail-ask ${ask.id}'),
            dense: true,
            title: Text(ask.title, maxLines: 2, overflow: TextOverflow.ellipsis),
            subtitle: switch (feature.actions.conversationTitle?.call(ask) ?? (ask.workspace.isEmpty ? null : folderName(ask.workspace))) {
              final where? => Text(where, maxLines: 1, overflow: TextOverflow.ellipsis),
              null => null,
            },
            onTap: () {
              widget.onChosen();
              feature.reveal(ask.id);
            },
          ),
        ),
    ]);
  }
}
