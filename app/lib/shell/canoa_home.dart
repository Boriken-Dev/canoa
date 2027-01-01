import 'dart:async';

import 'package:caney/shell.dart' show AppSection, PanelSlot, ShellForm, ShellFrameController, ShellPanel;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' as chat;
import 'package:material_ui/material_ui.dart';
import 'package:flutter/foundation.dart' show ValueListenable;
import 'package:flutter/services.dart' show KeyUpEvent;

import '../assistant/assistant.dart';
import '../assistant/assistant_panel.dart';
import '../asks/asks_feature.dart';
import '../asks/asks_view.dart';
import '../chat/composer.dart' show ComposerKit;
import '../chat/palette.dart' show shortcutTable;
import '../l10n/app_text.dart';
import '../chat/conversation_panels.dart';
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
import '../usage/spend_model.dart' show SpendRow;
import 'app_palette.dart';
import 'app_shortcuts.dart';
import 'hosts/hosts_controller.dart';
import 'canoa_layout.dart';
import 'rail_foot.dart';
import 'shell.dart';
import 'selected_builder.dart';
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
    this.onRelatedShown,
    this.onShowFullPage,
    this.startOptions,
    this.shortcutOverrides = const {},
    this.tasks,
    this.assistant,
    this.asks,
  });

  /// The assistant: its button in the rail, its shortcut and its panel over the app; null where the app has none (a client with no
  /// host). The chat-only app has no panel: it lists the assistant first among its conversations.
  final AssistantController? assistant;

  /// What the host's agents left for the person: the "For you" section and the marks on the conversations' rows; null where the app
  /// has no host or may not read them.
  final AsksFeature? asks;

  /// The host's installs, updates and removals, shown at the foot of the section rail.
  final StoreJobs? tasks;

  final LocalHostBridge? localHost;
  final ValueNotifier<SessionGrouping> grouping;
  final CanoaLayout layout;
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

  /// Told each time the chat-only app draws its index.
  final VoidCallback? onRelatedShown;

  /// Brings forward the full page a conversation was handed to.
  final VoidCallback? onShowFullPage;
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
    now: store.clock,
    asks: asks,
    onNewSession: onNewSession,
    onReopen: onReopen,
    running: running,
    onAttach: onAttach,
    grouping: grouping,
    initialScroll: layout.scroll(CanoaLayout.conversations),
    onScroll: (offset, {required end}) {
      layout.setScroll(CanoaLayout.conversations, offset);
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
    onAsks: asks?.show,
    onHosts: onHosts,
    onLoadout: onLoadout,
    onLoadouts: onLoadouts,
    onReopen: onReopen,
    shortcutOverrides: shortcutOverrides,
    chatOnly: chatOnly,
    sessionsOnly: sessionsOnly,
  );

  @override
  Widget build(BuildContext context) => _FrameHolder(
    panels: chatOnly ? null : () => ConversationPanels(store: store, surfaces: surfaces, layout: layout, handle: conversation),
    builder: _build,
  );

  Widget _build(BuildContext context, ShellFrameController frame, ConversationPanels? panels) {
    panels
      ?..noAgent = noAgent
      ..sessionSpend = sessionSpend
      ..sessionWatches = sessionWatches;
    final assistant = chatOnly ? null : this.assistant;
    // Hides or shows the index of the section shown; on a narrow window it opens the drawer, where the index is.
    void toggleIndex() {
      final control = frame.frame;
      if (control == null) return;
      if (control.hasNavigation) return control.openNavigation();
      final id = control.section;
      if (id != null && _sections(context, narrow: false, panels: null).any((each) => each.id == id && each.side != null)) layout.toggleSide(id);
    }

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
      onToggleIndex: toggleIndex,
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
          ? _layout(context, frame, panels)
          : Stack(fit: StackFit.expand, children: [
              _layout(context, frame, panels),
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

  Widget _layout(BuildContext context, ShellFrameController frame, ConversationPanels? panels) {
    final panelView = Uri.base.queryParameters['view'] == 'panel';
    final breakpoints = panelView ? panelViewBreakpoints : canoaBreakpoints;
    return LayoutBuilder(
      builder: (context, constraints) {
        final narrow = breakpoints.formFor(constraints.maxWidth) == ShellForm.drawer;
        return Selectable(
          child: CanoaFrame(
            controller: frame,
            offers: panels?.offers,
            layout: layout,
            breakpoints: breakpoints,
            tasks: tasks,
            strips: [if (localHost case final bridge?) LocalHostBanner(bridge: bridge)],
            railFoot: chatOnly
                ? null
                : RailFoot(
                    account: account,
                    accountDetail: accountDetail,
                    onSignOut: onSignOut,
                    onSwitchUser: onSwitchUser,
                    tasks: tasks,
                    assistant: assistant,
                    assistantKeys: shortcutTable(shortcutOverrides).keys('assistant'),
                  ),
            sections: _sections(context, narrow: narrow, panels: panels),
          ),
        );
      },
    );
  }

  /// The sections, in the rail's order.
  List<AppSection> _sections(BuildContext context, {required bool narrow, required ConversationPanels? panels}) {
    AppSection section(String id, String symbol, Widget main, {Widget? index, String? tooltip, bool atFoot = false, bool ownsLayoutToggles = false, bool ownsMenuButton = false, ShellPanel? right, ShellPanel? bottom, ValueListenable<int>? badge}) =>
        canoaSection(id: id, label: context.t('nav.$id'), symbol: symbol, main: main, index: index, tooltip: tooltip, atFoot: atFoot, ownsLayoutToggles: ownsLayoutToggles, ownsMenuButton: ownsMenuButton, right: right, bottom: bottom, badge: badge);
    return [
      section(
        CanoaLayout.conversations,
        'conversations',
        index: chatOnly ? _relatedRail() : _rail(context),
        ownsLayoutToggles: true,
        ownsMenuButton: true,
        right: panels?.panel(context, PanelSlot.right),
        bottom: panels?.panel(context, PanelSlot.bottom),
        // The selection is what the conversation in front is keyed by; its own changes it follows itself.
        SelectedBuilder<String?>(
          listenable: store,
          select: () => store.selectedId,
          builder: (context, selectedId) => ConversationView(
            key: ValueKey(selectedId ?? 'empty'),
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
            forYou: chatOnly ? asks?.due : null,
            onOpenFullApp: onOpenFullApp,
            onShowFullPage: onShowFullPage,
            panels: panels,
          ),
        ),
      ),
      if (!chatOnly) ...[
        if (asks case final asks?) section(AsksFeature.section, 'asks', AsksView(feature: asks), badge: asks.due),
        section(HostsController.section, 'hosts', hostsPage, index: hostsIndex),
        section('terminal', 'terminal', terminalMain, index: terminalIndex, ownsMenuButton: true),
        if (usagePage case final page?) section('usage', 'usage', page, index: usageIndex),
        if (secretsPage case final page?) section('secrets', 'secrets', page, index: secretsIndex),
        section('loadouts', 'loadouts', loadouts, index: loadoutsIndex),
        section('store', 'store', loadout, index: storeIndex, ownsLayoutToggles: true, ownsMenuButton: true),
        section('settings', 'settings', settings, tooltip: context.t('nav.settings_tooltip'), atFoot: true, ownsMenuButton: true),
      ],
    ];
  }

  Widget _relatedRail() => RelatedRail(
    asks: asks,
    onShown: onRelatedShown,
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

/// Keeps the frame's controller for the shortcuts bound above the frame.
class _FrameHolder extends StatefulWidget {
  const _FrameHolder({required this.panels, required this.builder});

  /// Makes the conversations' panels, once; null where there are none.
  final ConversationPanels Function()? panels;
  final Widget Function(BuildContext context, ShellFrameController frame, ConversationPanels? panels) builder;

  @override
  State<_FrameHolder> createState() => _FrameHolderState();
}

/// The frame's controller and the conversations' panels, which outlive a build.
class _FrameHolderState extends State<_FrameHolder> {
  final _frame = ShellFrameController();
  late final ConversationPanels? _panels = widget.panels?.call();

  @override
  void dispose() {
    _panels?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.builder(context, _frame, _panels);
}
