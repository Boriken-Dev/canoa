import 'dart:async';

import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' as chat;
import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart' show KeyUpEvent;

import '../assistant/assistant.dart';
import '../assistant/assistant_panel.dart';
import '../chat/composer.dart' show ComposerKit;
import '../chat/palette.dart' show appShortcutTable;
import '../l10n/app_text.dart';
import '../chat/conversation_view.dart';
import '../chat/session_watch.dart' show SessionWatches;
import '../client/related_rail.dart';
import '../client/relation.dart';
import '../client/relation_source.dart';
import '../extension/local_host.dart';
import '../extension/local_host_banner.dart';
import '../ledger/running_sessions.dart';
import '../ledger/session_ledger.dart';
import '../rail/session_groups.dart';
import '../rail/session_rail.dart';
import '../selectable.dart';
import '../session_store.dart';
import '../store/store_jobs.dart';
import '../theme/look.dart';
import '../usage/spend_model.dart' show SpendRow;
import 'app_palette.dart';
import 'app_shortcuts.dart';
import 'hosts/hosts_controller.dart';
import 'layout_state.dart';
import 'sections.dart';
import 'shell.dart';
import 'surface.dart' show WorkSurfaces;

/// The top-level app shell hosting Conversations and the Settings, Store, Loadouts, Usage, Secrets, Terminal and Hosts sections.
class CanoaHome extends StatelessWidget {
  const CanoaHome({
    super.key,
    required this.store,
    required this.onNewSession,
    required this.onSettings,
    this.onZoom,
    this.onHosts,
    this.onLoadout,
    this.onLoadouts,
    this.account,
    this.accountDetail,
    this.onSignOut,
    this.onSwitchUser,
    this.onReopen,
    this.running,
    this.onAttach,
    required this.conversation,
    this.kit = const ComposerKit(),
    this.renderers = chat.ChatRenderers.none,
    required this.welcome,
    this.noAgent = false,
    this.localHost,
    required this.grouping,
    required this.layout,
    required this.surfaces,
    required this.settings,
    required this.loadout,
    required this.loadouts,
    required this.hostsIndex,
    required this.hostsPage,
    required this.storeIndex,
    required this.loadoutsIndex,
    this.usageIndex,
    this.usagePage,
    this.secretsIndex,
    this.secretsPage,
    this.sessionSpend,
    this.sessionWatches,
    required this.terminalIndex,
    required this.terminalMain,
    this.chatOnly = false,
    this.relations,
    required this.onNewRelated,
    required this.onResumeRelated,
    this.onOpenFullApp,
    this.startOptions,
    this.shortcutOverrides = const {},
    this.tasks,
    this.assistant,
  });

  /// The assistant: its button in the rail, its shortcut and its panel over the app; null where the app has none (a client with no
  /// host). The chat-only app has no panel: it lists the assistant first among its conversations.
  final AssistantController? assistant;

  /// The host's installs, updates and removals, shown at the foot of the section rail.
  final StoreJobs? tasks;

  final LocalHostBridge? localHost;
  final ValueNotifier<SessionGrouping> grouping;
  final ShellLayout layout;
  final WorkSurfaces surfaces;
  final Widget settings, loadout, loadouts;
  final Widget hostsIndex, hostsPage, storeIndex, loadoutsIndex;
  final Widget? usageIndex, usagePage;
  final Widget? secretsIndex, secretsPage;
  final Widget terminalIndex, terminalMain;
  final bool chatOnly;
  final RelationSource? relations;
  final Future<void> Function(Relation relation) onNewRelated;
  final Future<void> Function(LedgerEntry entry) onResumeRelated;
  final VoidCallback? onOpenFullApp;
  final Widget? startOptions;
  final Future<SpendRow?> Function(String sessionId)? sessionSpend;

  /// The watches of the host's shared sessions; null where this key may not arm one.
  final SessionWatches? sessionWatches;
  final SessionStore store;
  final Widget welcome;
  final bool noAgent;
  final VoidCallback onNewSession;
  final ComposerKit kit;
  final chat.ChatRenderers renderers;
  final VoidCallback onSettings;

  /// Steps the interface's zoom by the sign of its argument, or back to 1 for 0; null where the app has no zoom.
  final void Function(int direction)? onZoom;
  final VoidCallback? onHosts;
  final VoidCallback? onLoadout, onLoadouts;
  final String? account;
  final String? accountDetail;
  final Future<void> Function()? onSignOut;
  final VoidCallback? onSwitchUser;
  final Future<void> Function(LedgerEntry)? onReopen;
  final RunningSessions? running;
  final Future<void> Function(RunningSession)? onAttach;
  final ConversationHandle conversation;
  final Map<String, String> shortcutOverrides;

  Widget _rail(BuildContext context) => SessionRail(
    store: store,
    onNewSession: onNewSession,
    onReopen: onReopen,
    running: running,
    onAttach: onAttach,
    grouping: grouping,
    initialScroll: layout.of(ShellLayout.conversations).scroll,
    onScroll: (offset, {required end}) {
      layout.setScroll(ShellLayout.conversations, offset);
      if (end) unawaited(layout.flush());
    },
    onSearch: () => unawaited(_palette(context, sessionsOnly: true)),
    onClose: conversation.close ?? store.close,
    onOpenWindow: conversation.popout?.available ?? false ? conversation.popout!.moveToNewWindow : null,
    opensInWindow: conversation.popout?.openInNewWindows ?? false,
  );

  Future<void> _palette(BuildContext context, {bool sessionsOnly = false}) => showAppPalette(
    context,
    store: store,
    grouping: grouping,
    conversation: conversation,
    onNewSession: onNewSession,
    onSettings: onSettings,
    onStop: () => stopActiveSession(store),
    onHosts: onHosts,
    onLoadout: onLoadout,
    onLoadouts: onLoadouts,
    onReopen: onReopen,
    shortcutOverrides: shortcutOverrides,
    chatOnly: chatOnly,
    sessionsOnly: sessionsOnly,
  );

  @override
  Widget build(BuildContext context) {
    final assistant = chatOnly ? null : this.assistant;
    Map<ShortcutActivator, VoidCallback> bindings() => buildAppShortcuts(
      context,
      store: store,
      grouping: grouping,
      layout: layout,
      surfaces: chatOnly ? WorkSurfaces(const []) : surfaces,
      conversation: conversation,
      kit: kit,
      onNewSession: onNewSession,
      onSettings: onSettings,
      onZoom: onZoom,
      onPalette: () => _palette(context),
      onAssistant: assistant != null && assistant.configured ? () => unawaited(assistant.toggle()) : null,
      overrides: shortcutOverrides,
    );
    final body = Focus(
      autofocus: true,
      // Push to talk ends when any key of the shortcut comes up.
      onKeyEvent: (_, event) {
        if (event is KeyUpEvent && kit.dictation?.holding == true) unawaited(kit.dictation!.release());
        return KeyEventResult.ignored;
      },
      child: assistant == null
          ? _layout(context)
          : Stack(fit: StackFit.expand, children: [
              _layout(context),
              AssistantPanel(controller: assistant, store: store, layout: layout, handle: conversation, kit: kit, renderers: renderers),
            ]),
    );
    if (assistant == null) return CallbackShortcuts(bindings: bindings(), child: body);
    // The shortcut is there only while the host has an assistant; the layout under it is not rebuilt when that changes.
    return ListenableBuilder(
      listenable: assistant,
      builder: (context, child) => CallbackShortcuts(bindings: bindings(), child: child!),
      child: body,
    );
  }

  Widget _layout(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        final narrow = AppShell.isNarrow(constraints.maxWidth) || Uri.base.queryParameters['view'] == 'panel';
        return Selectable(
          child: AppShell(
            layout: layout,
            narrow: narrow,
            account: account,
            accountDetail: accountDetail,
            onSignOut: onSignOut,
            onSwitchUser: onSwitchUser,
            indexWidth: context.shellLook.railWidth,
            banner: localHost == null ? null : LocalHostBanner(bridge: localHost!),
            selector: !chatOnly,
            tasks: tasks,
            assistant: chatOnly ? null : assistant,
            assistantKeys: appShortcutTable.firstWhere((spec) => spec.id == 'assistant').keysWith(shortcutOverrides),
            sections: [
              AppSection(
                id: ShellLayout.conversations,
                ownsLayoutControls: true,
                label: context.t('nav.conversations'),
                symbol: 'conversations',
                index: chatOnly ? _relatedRail() : _rail(context),
                main: ConversationView(
                  key: ValueKey(store.selectedId ?? 'empty'),
                  store: store,
                  narrow: narrow,
                  handle: conversation,
                  layout: layout,
                  surfaces: surfaces,
                  kit: kit,
                  renderers: renderers,
                  welcome: welcome,
                  noAgent: noAgent,
                  sessionSpend: sessionSpend,
                  sessionWatches: sessionWatches,
                  chatOnly: chatOnly,
                  onOpenFullApp: onOpenFullApp,
                ),
              ),
              if (!chatOnly) ...[
                AppSection(id: HostsController.section, label: context.t('nav.hosts'), symbol: 'hosts', index: hostsIndex, main: hostsPage),
                AppSection(id: 'terminal', label: context.t('nav.terminal'), symbol: 'terminal', index: terminalIndex, main: terminalMain),
                if (usagePage != null) AppSection(id: 'usage', label: context.t('nav.usage'), symbol: 'usage', index: usageIndex, main: usagePage!),
                if (secretsPage != null) AppSection(id: 'secrets', label: context.t('nav.secrets'), symbol: 'secrets', index: secretsIndex, main: secretsPage!),
                AppSection(id: 'loadouts', label: context.t('nav.loadouts'), symbol: 'loadouts', index: loadoutsIndex, main: loadouts),
                AppSection(id: 'store', label: context.t('nav.store'), symbol: 'store', index: storeIndex, main: loadout, ownsLayoutControls: true),
                AppSection(id: 'settings', label: context.t('nav.settings'), tooltip: context.t('nav.settings_tooltip'), symbol: 'settings', main: settings, atFoot: true),
              ],
            ],
          ),
        );
      },
    );
  }

  Widget _relatedRail() => RelatedRail(
    source: relations!,
    store: store,
    ledger: store.ledger,
    onNew: onNewRelated,
    onNewSession: onNewSession,
    onResume: onResumeRelated,
    onOpenFullApp: onOpenFullApp,
    running: running,
    onAttach: onAttach,
    startOptions: startOptions,
    assistant: assistant,
  );
}
