import 'dart:async';
import 'dart:math' show max;

import 'package:caney/shell.dart' show NoticeKind, ShellNotices;
import 'package:coqui_acp_chat/coqui_acp_chat.dart' show SessionUsage;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' as chat;
import 'package:flutter/foundation.dart' show ValueListenable;
import 'package:material_ui/material_ui.dart';

import '../acp/client.dart' show AcpSessionInfo;
import '../brand.dart';
import '../highlight/highlighted.dart' show highlightRenderers;
import '../history/session_import.dart' show earlierPage;
import '../l10n/app_text.dart';
import '../popout/hub_tabs.dart' show HubTabStrip;
import '../popout/popout_hub.dart' show PopoutHub;
import '../popout/popout_window.dart' show windowFailure;
import '../profile/report.dart';
import '../rail/session_groups.dart' show RowState, rowStateOf;
import '../selectable.dart';
import '../session_store.dart';
import '../shell/app_palette.dart';
import '../shell/layout_controls.dart';
import '../shell/canoa_layout.dart';
import '../shell/surface.dart';
import '../surfaces/files_surface.dart';
import '../surfaces/subagents_surface.dart' show SubagentsSurface;
import '../surfaces/terminal_surface.dart';
import '../theme/look.dart';
import '../usage/limits_group.dart' show LimitStopCard;
import 'answer_lines.dart';
import 'request_ending_card.dart';
import '../usage/spend_model.dart' show SpendRow;
import '../workspace/open_in.dart' show workspaceOpener;
import '../workspace/open_in_ui.dart';
import 'child_thread.dart';
import 'conversation_panels.dart';
import 'activity_strip.dart';
import 'attach_drop.dart';
import 'composer.dart';
import 'delegation_row.dart';
import 'conversation_find.dart';
import 'conversation_tools.dart';
import 'side_chat.dart';
import 'delegation_view.dart';
import 'file_links.dart';
import 'inspector.dart' show changeTotals;
import 'kept_terminals.dart';
import 'inspector_surfaces.dart' show DetailsSurface;
import 'new_session_view.dart';
import 'presence.dart';
import '../roles/role_ask.dart';
import '../roles/role_served_line.dart';
import 'reply_voice.dart';
import 'run_in_terminal.dart';
import 'session_views.dart';
import 'session_watch.dart' show SessionWatches;
import 'turn_actions.dart';
import 'web_picture.dart';

/// Below this header width the actions fold into a menu and the state chip into an icon: the full row of buttons, the Bypass mark and the
/// state chip need about this much.
const _headerTightWidth = 780.0;

/// The conversation view: header, transcript, permission/question/secret prompts, composer, and optional work panels.
class ConversationView extends StatefulWidget {
  const ConversationView({
    super.key,
    required this.store,
    required this.narrow,
    required this.handle,
    required this.layout,
    required this.surfaces,
    this.kit = const ComposerKit(),
    this.renderers = chat.ChatRenderers.none,
    required this.welcome,
    this.noAgent = false,
    this.sessionSpend,
    this.sessionWatches,
    this.chatOnly = false,
    this.forYou,
    this.onOpenFullApp,
    this.onShowFullPage,
    this.only,
    this.assistant,
    this.panels,
  });

  /// The one conversation this view draws, whichever the store has selected; null draws the selected one.
  final ChatSession? only;

  /// Set for the assistant's panel: the conversation is [only], the composer offers just the source and model, and the header's close
  /// button hides the panel.
  final AssistantView? assistant;

  final bool chatOnly;

  /// How many asks wait, for the button that opens the index where the index is all that lists them.
  final ValueListenable<int>? forYou;
  final VoidCallback? onOpenFullApp;

  /// Brings forward the full page a conversation was handed to, from the line that says where it went; null where there is none.
  final VoidCallback? onShowFullPage;
  final Widget welcome;
  final bool noAgent;
  final Future<SpendRow?> Function(String sessionId)? sessionSpend;

  /// The watches of the host's shared sessions; null where this key may not arm one.
  final SessionWatches? sessionWatches;
  final ConversationHandle handle;
  final ComposerKit kit;
  final chat.ChatRenderers renderers;
  final SessionStore store;
  final bool narrow;
  final CanoaLayout layout;
  final WorkSurfaces surfaces;

  /// The conversation's right and bottom panels, which the frame draws; none where the view has no panels.
  final ConversationPanels? panels;

  @override
  State<ConversationView> createState() => _ConversationViewState();
}

/// What the assistant's panel asks of the conversation view it holds.
final class AssistantView {
  const AssistantView({required this.onHide, required this.onWiden, this.onPoppedOut, this.onMemories});

  /// Shows the assistant's memories in the panel in place of the conversation.
  final VoidCallback? onMemories;

  /// Hides the panel; the conversation goes on.
  final VoidCallback onHide;

  /// Moves the conversation into the centre of the app.
  final VoidCallback onWiden;

  /// Told once the conversation is in a window of its own.
  final VoidCallback? onPoppedOut;
}

class _ConversationViewState extends State<ConversationView> {
  final TextEditingController _input = TextEditingController();

  /// The conversation shown: the one this view was given, else the store's selected one.
  ChatSession? get _shown => widget.only ?? widget.store.selected;
  final FocusNode _composerFocus = FocusNode();
  final _transcript = GlobalKey<chat.ChatTranscriptState>();
  final _scroll = ScrollController();

  /// The find bar of this conversation.
  final _find = ConversationFinder();

  void _onFind() {
    if (mounted) setState(() {});
  }

  void _keepText() {
    final session = _shown;
    if (session != null) widget.store.keepDraftText(session, _input.text);
  }

  @override
  void initState() {
    super.initState();
    final session = _shown;
    if (session != null) _input.text = session.draftText;
    _input.addListener(_keepText);
    widget.store.addListener(_followReplies);
    widget.store.addListener(_storeChanged);
    _find.addListener(_onFind);
    if (session?.pendingPlace case final place?) _showPlace(session!, place);
    widget.handle
      ..owner = this
      ..focusComposer = _composerFocus.requestFocus
      ..showChanges = widget.chatOnly
          ? null
          : () {
              final session = _shown;
              if (session != null && !session.isDraft) _showInspector(session);
            }
      ..find = () {
        final session = _shown;
        if (session != null && !session.isDraft) _find.show();
      }
      ..tools = () {
        final session = _shown;
        return session == null || session.isDraft ? const [] : conversationTools(context, session, _find, onSide: () => _openSide(session));
      }
      ..addText = _addToComposer
      ..setDraftText = (session, text) {
        if (identical(_shown, session) && _input.text != text) _input.text = text;
      }
      ..placeFromEnd = (() => _scroll.hasClients ? _scroll.position.extentAfter : null)
      ..showPlace = _showPlace
      ..insert = (text) {
        _input.value = TextEditingValue(text: text, selection: TextSelection.collapsed(offset: text.length));
        _composerFocus.requestFocus();
      };
  }

  /// Scrolls the transcript to [fromEnd] logical pixels short of its end, as soon as it has laid out enough to; a conversation
  /// handed over from another page opens where the person was in it.
  void _showPlace(ChatSession session, double fromEnd, [int tries = 30]) {
    session.pendingPlace = null;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !identical(_shown, session)) return;
      if (!_scroll.hasClients || _scroll.position.maxScrollExtent <= 0) {
        if (tries > 0) _showPlace(session, fromEnd, tries - 1);
        return;
      }
      _scroll.jumpTo(max(0, _scroll.position.maxScrollExtent - fromEnd));
    });
    // A callback after the next frame waits for one that nothing else may ask for.
    WidgetsBinding.instance.scheduleFrame();
  }

  /// The store told of a change: the view is drawn again unless it was about the content of another conversation.
  void _storeChanged() {
    if (mounted && widget.store.noticeReaches(_shown)) setState(() {});
  }

  void _followReplies() {
    final reader = widget.kit.reader, session = _shown;
    if (reader == null || !reader.voiceMode || session == null || session.isDraft || session.openChild != null) return;
    followReplies(reader, session.id, session.messages, working: session.status == SessionStatus.working);
  }

  /// What the renderers of the last [_renderersFor] were made of; the renderers are made again only when one of these is another.
  Object? _renderersOf;
  chat.ChatRenderers _renderers = chat.ChatRenderers.none;
  Object? _childRenderersOf;
  chat.ChatRenderers _childRenderers = chat.ChatRenderers.none;

  chat.ChatRenderers _childRenderersFor() {
    final reader = widget.kit.reader;
    final made = (reader, reader?.available, widget.renderers);
    if (_childRenderersOf != made) {
      final base = reader == null ? delegationRenderers : delegationRenderers.merge(replyRenderers(reader));
      _childRenderers = base.merge(widget.renderers);
      _childRenderersOf = made;
    }
    return _childRenderers;
  }

  /// The map of [_terminalsOf]'s terminals, which stays the same while nothing in them changes.
  final _terminals = KeptTerminals();

  /// The renderers of [session]'s transcript: one object, so that the transcript draws an item again only when its entry changed or
  /// the renderers did. What a renderer reads when it draws is in the record below, and the renderers are made again when any of it
  /// changes; what else they read (the theme, the language, the reader's state) they listen to themselves.
  chat.ChatRenderers _renderersFor(ChatSession session) {
    final reader = widget.kit.reader;
    final handle = widget.handle;
    final hasFiles = _filesSurface(session) != null;
    final hasTerminal = _terminalSurface(session) != null;
    final rewind = handle.rewind != null && handle.resend != null && (handle.canRewind?.call(session) ?? false);
    final made = (
      session,
      reader,
      reader?.available,
      FilesSurface.workspaceOf(session),
      hasFiles,
      hasTerminal,
      rewind ? (handle.rewind, handle.resend, _turnsOf(session)) : null,
      widget.renderers,
    );
    if (_renderersOf != made) {
      final openFile = hasFiles ? (String path) => _openInFiles(session, path) : null;
      var renderers = highlightRenderers.merge(filePathRenderers(root: FilesSurface.workspaceOf(session), onOpenFile: openFile, reader: reader))
          .merge(delegationRenderers)
          .merge(terminalRenderers(offered: () => hasTerminal, run: (command) => unawaited(_runInTerminal(session, command))));
      if (rewind) renderers = renderers.merge(turnRenderers(session, TurnActions(rewind: handle.rewind!, resend: handle.resend!)));
      _renderers = renderers.merge(widget.renderers);
      _renderersOf = made;
    }
    return _find.decorate(_renderers, session);
  }

  /// Where the person's messages of [session] stand, which a message's number among them depends on: how many there are and the first.
  (int, Object?) _turnsOf(ChatSession session) {
    var count = 0;
    Object? first;
    for (final message in session.messages) {
      if (message.role != MessageRole.user) continue;
      first ??= message;
      count++;
    }
    return (count, first == null ? null : identityHashCode(first));
  }

  void _addToComposer(String text) {
    final had = _input.text;
    final joined = had.isEmpty || had.endsWith('\n') ? '$had$text' : '$had\n$text';
    _input.value = TextEditingValue(text: joined, selection: TextSelection.collapsed(offset: joined.length));
  }

  void _showInspector(ChatSession session) => widget.panels?.toggleSurface(context, session, DetailsSurface.surfaceId);

  void _openSurface(ChatSession session, String id) => widget.panels?.openSurface(session, id);

  /// The shells open for [session], if its Terminal surface has made any.
  TerminalWorkspaceHandle? _openTerminalWorkspace(ChatSession? session) =>
      session == null ? null : widget.panels?.terminalWorkspace(session);

  TerminalSurface? _terminalSurface(ChatSession session) => widget.panels?.terminalSurface(session);

  FilesSurface? _filesSurface(ChatSession session) => widget.panels?.filesSurface(session);

  void _openInFiles(ChatSession session, String path) => widget.panels?.openInFiles(session, path);

  Future<void> _runInTerminal(ChatSession session, String command) async => widget.panels?.runInTerminal(session, command);

  @override
  void dispose() {
    if (identical(widget.handle.owner, this)) {
      widget.handle
        ..owner = null
        ..focusComposer = null
        ..showChanges = null
        ..find = null
        ..tools = null
        ..addText = null
        ..setDraftText = null
        ..placeFromEnd = null
        ..showPlace = null
        ..insert = null;
    }
    _find
      ..removeListener(_onFind)
      ..dispose();
    _input.removeListener(_keepText);
    widget.store.removeListener(_followReplies);
    widget.store.removeListener(_storeChanged);
    _composerFocus.dispose();
    _scroll.dispose();
    _input.dispose();
    super.dispose();
  }

  Future<void> _showEarlier(ChatSession session) async {
    final notices = ShellNotices.maybeOf(context);
    final handle = widget.handle;
    final brought = <String>{};
    final picked = await showSelectableDialog<AcpSessionInfo>(
      context: context,
      builder: (context) => EarlierConversations(
        list: (cursor) => earlierPage(
          cursor,
          imported: (handle.canListImported?.call(session) ?? false) ? () => handle.imported!(session) : null,
          agent: widget.store.canListEarlier(session) ? (next) => widget.store.earlierSessions(session, cursor: next) : null,
          onImported: brought.addAll,
        ),
      ),
    );
    if (picked == null) return;
    try {
      if (brought.contains(picked.id)) {
        await handle.showImported!(session, picked);
      } else {
        await widget.store.openEarlier(session, picked);
      }
    } catch (error) {
      notices?.show('That conversation could not be opened: $error', kind: NoticeKind.error);
    }
  }

  void _queuedToComposer(String text) {
    final current = _input.text;
    final joined = current.trim().isEmpty ? text : '$current\n\n$text';
    _input.value = TextEditingValue(text: joined, selection: TextSelection.collapsed(offset: joined.length));
    _composerFocus.requestFocus();
  }

  /// Opens the side chat on [session], with [question] asked at once when it is not empty.
  void _openSide(ChatSession session, [String question = '']) =>
      unawaited(showSideChat(context, store: widget.store, parent: session, question: question, renderers: _renderersFor(session)));

  void _send({bool steer = false}) {
    final text = _input.text;
    final session = _shown;
    // `/btw` and a question is a side chat, whichever agent the conversation is with: nothing of it reaches the conversation.
    final question = session == null || session.isDraft ? null : sideQuestionOf(text);
    if (session != null && question != null) {
      _input.clear();
      _openSide(session, question);
      return;
    }
    final attached = session?.attachments.isNotEmpty ?? false;
    if (text.trim().isEmpty && !attached) return;
    final starting = session != null && session.isDraft;
    try {
      _input.clear();
      unawaited(widget.store.sendText(text, steer: steer, to: session).catchError((Object error) {
        if (!mounted) return;
        if (session != null && !identical(_shown, session)) {
          widget.store.keepDraftText(session, text);
        } else if (_input.text.isEmpty) {
          _input.text = text;
        }
        final started = session?.remoteSessionId != null;
        ShellNotices.maybeOf(context)?.show('${steer ? 'Not steered' : starting && !started ? 'Not started' : 'Message not accepted'}: ${reasonOf(error)}', kind: NoticeKind.error);
      }));
    } on StateError {
      ShellNotices.maybeOf(context)?.show('Connect to a host before sending.', kind: NoticeKind.warning);
    }
    _transcript.currentState?.jumpToLatest();
  }

  static String _subtitle(ChatSession? session) => session == null ? 'Multi-session agent chat' : session.agent;

  static String _state(BuildContext context, ChatSession? session) =>
      (session == null ? RowState.offline : rowStateOf(session)).word(AppText.of(context));

  Future<void> _popOut(ChatSession session) async {
    final failed = windowFailure(context);
    try {
      await widget.handle.popout!.moveToNewWindow(session);
      widget.assistant?.onPoppedOut?.call();
    } catch (error) {
      failed(error, tryAgain: () => unawaited(_popOut(session)));
    }
  }

  (String, IconData, VoidCallback)? _workspaceEntry(ChatSession? session) {
    if (session == null) return null;
    final workspace = workspaceOpener.workspaceOf(place: session.place, cwd: session.cwd, endpoint: session.endpoint, peerId: session.peerId);
    if (workspace.target == null && workspace.reason == null) return null;
    return (
      'Open the workspace',
      Icons.folder_open,
      () => unawaited(showWorkspaceActions(context, opener: workspaceOpener, target: workspace.target, reason: workspace.reason)),
    );
  }

  List<Widget> _headerActions(ChatSession? session, {bool tight = false}) {
    final actions = <(String, IconData, VoidCallback)>[
      if (session != null && (widget.store.canListEarlier(session) || (widget.handle.canListImported?.call(session) ?? false)))
        ('Earlier conversations', Icons.history, () => unawaited(_showEarlier(session))),
      if (session != null && !session.isDraft) ...conversationTools(context, session, _find, onSide: () => _openSide(session)),
      if (session != null && !session.isDraft && !widget.chatOnly) ('Session details', Icons.view_sidebar_outlined, () => _showInspector(session)),
      if (session != null && !widget.chatOnly && (widget.handle.moveTargets?.call(session).isNotEmpty ?? false))
        ('Move to…', Icons.drive_file_move_outlined, () => unawaited(widget.handle.move!(context, session))),
      if (session != null && !widget.narrow && !session.isDraft && (widget.handle.popout?.available ?? false))
        if (widget.handle.popout!.isPoppedOut(session))
          (context.t('window.bring_back'), Icons.close_fullscreen, () => unawaited(widget.handle.popout!.dockBack(session)))
        else
          (context.t('window.open'), Icons.open_in_new, () => unawaited(_popOut(session))),
      if (widget.assistant case final assistant? when session != null && !session.isDraft)
        (context.t('assistant.widen'), Icons.open_in_full, assistant.onWiden),
      if (widget.assistant?.onMemories case final memories? when session != null && !session.isDraft)
        (context.t('memories.title'), Icons.psychology_outlined, memories),
      if (!widget.chatOnly) ?_workspaceEntry(session),
      if (widget.chatOnly && widget.onOpenFullApp != null)
        // The extension's side panel opens the conversation in front in a page of its own, as the browser's own tab.
        (Uri.base.queryParameters['view'] == 'panel' ? context.t('window.full_page') : 'Open in ${Brand.name}', Icons.open_in_new, widget.onOpenFullApp!),
      if (session?.profile case final report?)
        ('Profile', Icons.tune, () => unawaited(showSelectableDialog<void>(context: context, builder: (_) => ProfileReportDialog(report: report)))),
    ];
    if (!(widget.narrow || tight) || actions.length < 2) {
      return [for (final (tooltip, icon, onPressed) in actions) IconButton(tooltip: tooltip, icon: Icon(icon), onPressed: onPressed)];
    }
    return [
      PopupMenuButton<VoidCallback>(
        tooltip: 'More',
        onSelected: (chosen) => chosen(),
        itemBuilder: (context) => [
          for (final (label, icon, onPressed) in actions) PopupMenuItem(value: onPressed, child: ListTile(leading: Icon(icon), title: Text(label))),
        ],
      ),
    ];
  }

  Widget _indexIcon() => switch (widget.forYou) {
    null => const Icon(Icons.menu),
    final waiting => ValueListenableBuilder<int>(
      valueListenable: waiting,
      builder: (context, count, _) => Badge.count(count: count, isLabelVisible: count > 0, child: const Icon(Icons.menu)),
    ),
  };

  @override
  Widget build(BuildContext context) {
    final chosen = _shown;
    final session = chosen != null && widget.noAgent && chosen.isDraft && !widget.store.isStarting(chosen) ? null : chosen;
    if (session?.firstSent case final sent? when _input.text == sent && !widget.store.isStarting(session!)) {
      session.firstSent = null;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && _input.text == sent) _input.clear();
      });
    }

    final tabs = widget.chatOnly ? null : widget.handle.popout;
    // The start screen of a new session is no conversation yet: no title, state or close button over it, and no tab.
    final start = session != null && session.isDraft && !widget.store.isStarting(session);
    final conversation = Column(children: [
      if (tabs != null) HubTabStrip(hub: tabs, windowKey: PopoutHub.mainKey),
      Material(
        color: context.shellLook.bar,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
          child: LayoutBuilder(
            builder: (context, headerBox) => Row(children: [
              if (widget.narrow)
                Builder(builder: (inner) => IconButton(key: const ValueKey('open-navigation'), tooltip: 'Sessions', icon: _indexIcon(), onPressed: () => Scaffold.of(inner).openDrawer())),
              Expanded(
                child: start ? const SizedBox.shrink() : Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                  Text(widget.assistant != null ? context.t('assistant.title') : session?.title ?? Brand.name, style: const TextStyle(fontSize: 17, fontWeight: FontWeight.w600), maxLines: 1, overflow: TextOverflow.ellipsis),
                  Text(_subtitle(session), style: Theme.of(context).textTheme.bodySmall, maxLines: 1, overflow: TextOverflow.ellipsis),
                ]),
              ),
              if (!start && session != null && !session.isDraft && !widget.chatOnly)
                if (changeTotals(session) case (final added, final removed))
                  _ChangesChip(added: added, removed: removed, onPressed: () => _showInspector(session)),
              if (!start && session != null && session.others.isNotEmpty) PresenceMark(others: session.others, narrow: widget.narrow),
              if (!start && session != null && widget.store.inBypass(session)) _BypassMark(narrow: widget.narrow),
              if (!start) ..._headerActions(session, tight: headerBox.maxWidth < _headerTightWidth),
              if (session != null && !start)
                if (widget.assistant case final assistant?)
                  IconButton(
                    key: const Key('assistant-hide'),
                    tooltip: context.t('assistant.hide'),
                    icon: const Icon(Icons.close),
                    onPressed: assistant.onHide,
                  )
                else
                  IconButton(
                    tooltip: 'Close conversation',
                    icon: const Icon(Icons.close),
                    onPressed: () => unawaited((widget.handle.close ?? widget.store.close)(session)),
                  ),
              if (session == null || start)
                const SizedBox.shrink()
              else if (widget.narrow || headerBox.maxWidth < _headerTightWidth)
                Tooltip(message: _state(context, session), child: const Padding(padding: EdgeInsets.all(8), child: Icon(Icons.hub_outlined, size: 18)))
              else
                Chip(key: const Key('session-state-chip'), avatar: const Icon(Icons.hub_outlined, size: 16), label: Text(_state(context, session)), visualDensity: VisualDensity.compact),
              if (!widget.narrow && !widget.chatOnly)
                LayoutToggles(
                  layout: widget.layout,
                  section: CanoaLayout.conversations,
                  hasIndex: true,
                  hasRight: session != null && widget.surfaces.offers(session, SurfaceSlot.right),
                  hasBottom: session != null && widget.surfaces.offers(session, SurfaceSlot.bottom),
                ),
            ]),
          ),
        ),
      ),
      if (session == null)
        Expanded(child: widget.welcome)
      else if (session.isDraft && !widget.store.isStarting(session))
        Expanded(child: _dropping(session, NewSessionView(store: widget.store, session: session, kit: widget.kit, simple: _simple, composer: _composerFor(session, centred: true))))
      else if (session.openChild != null && session.tasks[session.openChild!] != null)
        Expanded(
          child: ChildThreadView(
            store: widget.store,
            session: session,
            task: session.tasks[session.openChild!]!,
            renderers: _childRenderersFor(),
            reader: widget.kit.reader,
            narrow: widget.narrow,
          ),
        )
      else ...[
        _find.bar(session),
        if (widget.chatOnly && session.handedOver) _HandedOverLine(onShow: widget.onShowFullPage),
        // The request waits under the transcript, in the room the composer and what sits between leave: the card has a share of it and
        // the transcript the rest, so its answers are in view at any height.
        Expanded(
          child: Column(children: [
              Expanded(
                child: _dropping(
                  session,
                  // The transcript's own selection area: a drag or Select all in it takes nothing of the screen around it.
                  SelectionArea(
                    child: chat.ChatTranscript(
                      key: _transcript,
                      controller: _scroll,
                      entries: withAnswers(context, session,
                          delegationEntries(session, onOpen: (id) => widget.store.openChild(session, id), now: widget.store.clock),
                          now: widget.store.clock()),
                      terminals: _terminals.of(session.terminals),
                      plan: session.plan,
                      working: session.status == SessionStatus.working || widget.store.isStarting(session),
                      agentName: session.agent,
                      density: _find.searching ? chat.ChatDensity.verbose : null,
                      turns: [for (final turn in session.chat.turns) chat.TurnSpan.of(turn)],
                      renderers: withWebPictures(_renderersFor(session)),
                      narrow: widget.narrow,
                    ),
                  ),
                ),
              ),
            if (session.pendingPermissions.isNotEmpty)
              SessionPermissionCard(store: widget.store, session: session)
            else if (session.ending != null)
              RequestEndingCard(store: widget.store, session: session),
          ]),
        ),
        ListenableBuilder(
          listenable: widget.surfaces.of(session.id),
          builder: (context, _) {
            final workspace = _openTerminalWorkspace(session);
            Widget strip() {
              final openShells = workspace?.shells ?? 0;
              final runningShells = workspace?.runningShells ?? 0;
              if (!SessionActivityStrip.visibleFor(session, openShells: openShells, runningShells: runningShells)) {
                return const SizedBox.shrink();
              }
              return SessionActivityStrip(
                session: session,
                openShells: openShells,
                runningShells: runningShells,
                onOpenSubagents: widget.chatOnly ? null : () => _openSurface(session, SubagentsSurface.surfaceId),
                onOpenDetails: widget.chatOnly ? null : () => _openSurface(session, DetailsSurface.surfaceId),
                onOpenTerminal: widget.chatOnly ? null : () => _openSurface(session, TerminalSurface.surfaceId),
                onStopSubagents: () => unawaited(widget.store.stopTasks(session)),
              );
            }
            return workspace == null ? strip() : ListenableBuilder(listenable: workspace, builder: (context, _) => strip());
          },
        ),
        if (session.status == SessionStatus.working && session.tasks.live.isNotEmpty)
          DelegationWaiting(
            children: [for (final task in session.tasks.live) ChildView.of(task)],
            onStop: () => unawaited(widget.store.stopTasks(session)),
          ),
        if (session.accountOffer != null) SessionAccountOffer(store: widget.store, session: session),
        if (widget.kit.roles case final roles?)
          SessionServedLine(session: session, roles: roles, sources: widget.kit.sourcesFor(session)),
        if (session.roleAsk != null && widget.kit.roles != null)
          SessionRoleAsk(store: widget.store, session: session, roles: widget.kit.roles!, sources: widget.kit.sourcesFor(session)),
        if (session.queue.isNotEmpty || session.steering.isNotEmpty) SessionQueuePanel(store: widget.store, session: session, toComposer: _queuedToComposer),
        if (widget.store.limitStop(session) case final stop?)
          Padding(
            padding: const EdgeInsets.fromLTRB(12, 0, 12, 8),
            child: LimitStopCard(
              stop: stop,
              onContinue: () => unawaited(widget.store.continueThroughLimit(session)),
              onOpenLimits: widget.store.onOpenLimits,
            ),
          ),
        if (session.pendingQuestions.isNotEmpty) SessionQuestionCard(store: widget.store, session: session),
        if (session.pendingSecrets.isNotEmpty) SessionSecretCard(store: widget.store, session: session),
        chat.UsageFooter(text: chat.describeUsage(SessionUsage(cost: session.usage.cost, currency: session.usage.currency), spend: session.spend)),
        Container(
          padding: const EdgeInsets.fromLTRB(12, 8, 12, 20),
          child: Center(
            heightFactor: 1,
            child: ConstrainedBox(
              constraints: BoxConstraints(maxWidth: context.chatLook.messageWidth + 100),
              child: Column(mainAxisSize: MainAxisSize.min, children: [
                _composerFor(session),
              ]),
            ),
          ),
        ),
      ],
    ]);
    return conversation;
  }

  Widget _composerFor(ChatSession session, {bool centred = false}) => SessionComposer(
    store: widget.store,
    session: session,
    controller: _input,
    focusNode: _composerFocus,
    kit: widget.kit,
    centred: centred,
    enabled: !widget.store.isStarting(session) &&
        (session.status == SessionStatus.preview ||
            session.status == SessionStatus.draft ||
            session.status == SessionStatus.connected ||
            session.status == SessionStatus.working),
    onSend: _send,
    onSteer: () => _send(steer: true),
    working: session.status == SessionStatus.working,
    onStop: () {
      final notices = ShellNotices.maybeOf(context);
      unawaited(widget.store.cancelSession(session).catchError((Object error) {
        notices?.show('Could not stop: $error', kind: NoticeKind.error);
      }));
    },
    commands: session.commands,
    assistant: widget.assistant != null,
    simple: _simple,
  );

  /// Whether this is the chat-only app's own conversation: a composer with only the source and model, and a start screen that asks
  /// for no folder. The assistant's panel has its own.
  bool get _simple => widget.chatOnly && widget.assistant == null;

  Widget _dropping(ChatSession session, Widget child) => AttachDrop(store: widget.store, session: session, kit: widget.kit, child: child);
}

class _ChangesChip extends StatelessWidget {
  const _ChangesChip({required this.added, required this.removed, required this.onPressed});

  final int added, removed;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final look = context.chatLook;
    final mono = TextStyle(fontFamily: look.codeFont, fontSize: 12, fontWeight: FontWeight.w600);
    return Tooltip(
      message: 'Changes',
      child: InkWell(
        key: const ValueKey('changes chip'),
        onTap: onPressed,
        borderRadius: BorderRadius.circular(12),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 6),
          child: Row(mainAxisSize: MainAxisSize.min, children: [
            Text('+$added', style: mono.copyWith(color: look.success)),
            const SizedBox(width: 4),
            Text('−$removed', style: mono.copyWith(color: look.danger)),
          ]),
        ),
      ),
    );
  }
}

class _BypassMark extends StatelessWidget {
  const _BypassMark({required this.narrow});

  final bool narrow;

  static const message = 'Bypass: each request that offers to allow is allowed without asking you.';

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return Tooltip(
      message: message,
      child: Padding(
        key: const Key('bypass-mark'),
        padding: const EdgeInsets.symmetric(horizontal: 4),
        child: narrow
            ? Icon(Icons.fast_forward_outlined, size: 18, color: scheme.tertiary)
            : Chip(
                avatar: Icon(Icons.fast_forward_outlined, size: 16, color: scheme.onTertiaryContainer),
                label: Text('Bypass', style: TextStyle(color: scheme.onTertiaryContainer)),
                backgroundColor: scheme.tertiaryContainer,
                side: BorderSide.none,
                visualDensity: VisualDensity.compact,
              ),
      ),
    );
  }
}

/// The line a side panel shows over a conversation it handed to a full page: where it went, and the way back to it.
class _HandedOverLine extends StatelessWidget {
  const _HandedOverLine({required this.onShow});

  final VoidCallback? onShow;

  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    liveRegion: true,
    child: Material(
      key: const Key('handed-over-line'),
      color: context.shellLook.bar,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 4),
        child: Row(children: [
          const Icon(Icons.open_in_new, size: 16),
          const SizedBox(width: 8),
          Expanded(child: Text(context.t('handover.line'), style: Theme.of(context).textTheme.bodySmall)),
          if (onShow != null) TextButton(key: const Key('handed-over-show'), onPressed: onShow, child: Text(context.t('handover.show'))),
        ]),
      ),
    ),
  );
}
