import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' show ChatLookOf;
import 'dart:async';

import 'package:flutter/foundation.dart' show TargetPlatform, defaultTargetPlatform;
import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';

import '../asks/asks_feature.dart';
import '../brand.dart';
import '../l10n/app_text.dart';
import '../listenable.dart';
import '../ledger/ledger_list.dart';
import '../ledger/running_sessions.dart';
import '../ledger/session_ledger.dart';
import '../popout/popout_window.dart' show windowFailure;
import '../selectable.dart';
import '../session_store.dart';
import '../sources/source_icons.dart';
import '../sources/sources.dart' show AgentSource;
import '../theme/canoa_mark.dart';
import '../shell/selected_builder.dart';
import '../theme/look.dart';
import 'session_groups.dart';


/// The Conversations index: the wordmark, entries for what the person starts or opens, the sessions grouped by what they have
/// for the person, and the conversations the ledger keeps. On a phone it is in the drawer, beside the section selector.
class SessionRail extends StatefulWidget {
  const SessionRail({
    super.key,
    required this.store,
    required this.onNewSession,
    required this.onSearch,
    required this.onClose,
    this.onOpenWindow,
    this.opensInWindow = false,
    this.onReopen,
    this.running,
    this.onAttach,
    this.grouping,
    this.initialScroll = 0,
    this.onScroll,
    this.now = DateTime.now,
    this.touch,
    this.asks,
  });

  final SessionStore store;
  final VoidCallback onNewSession;

  /// Opens the palette on the sessions.
  final VoidCallback onSearch;

  /// Ends a conversation here, asking first about anything it made.
  final Future<void> Function(ChatSession) onClose;

  /// Opens a conversation in a window of its own, or brings its window forward; null where this platform has none.
  final Future<void> Function(ChatSession)? onOpenWindow;

  /// Whether a plain click on a conversation opens it in a window of its own rather than showing it here; only where [onOpenWindow]
  /// is given.
  final bool opensInWindow;
  final Future<void> Function(LedgerEntry)? onReopen;

  /// The sessions the host keeps running for several clients, listed above the earlier ones, and what joins one.
  final RunningSessions? running;
  final Future<void> Function(RunningSession)? onAttach;

  /// Where the list starts, and what hears it scroll: the offset, and whether the scrolling has ended.
  final double initialScroll;
  final void Function(double offset, {required bool end})? onScroll;

  /// How the sessions are grouped; the rail keeps its own when null.
  final ValueNotifier<SessionGrouping>? grouping;

  /// The time ages are counted from.
  final DateTime Function() now;

  /// Whether the menu button always shows, as a touch screen needs; null follows the platform.
  final bool? touch;

  /// What the agents left for the person, which a conversation's row marks while any waits; null where the app reads none.
  final AsksFeature? asks;

  @override
  State<SessionRail> createState() => _SessionRailState();
}

bool get _touchPlatform => defaultTargetPlatform == TargetPlatform.android || defaultTargetPlatform == TargetPlatform.iOS;

class _SessionRailState extends State<SessionRail> {
  /// The folded groups the person opened, by key.
  final Set<String> _opened = {};

  late final ScrollController _scroll = ScrollController(initialScrollOffset: widget.initialScroll)
    ..addListener(() => widget.onScroll?.call(_scroll.offset, end: false));
  late final ValueNotifier<SessionGrouping> _own = ValueNotifier(SessionGrouping.status);
  ValueNotifier<SessionGrouping> get _grouping => widget.grouping ?? _own;

  @override
  void dispose() {
    _scroll.dispose();
    _own.dispose();
    super.dispose();
  }

  void _closeDrawer(BuildContext context) {
    if (Scaffold.maybeOf(context)?.isDrawerOpen ?? false) Navigator.pop(context);
  }

  Future<void> _openWindow(BuildContext context, ChatSession session) async {
    final failed = windowFailure(context);
    try {
      await widget.onOpenWindow!(session);
    } on Object catch (error) {
      failed(error, tryAgain: () => unawaited(_openWindow(context, session)));
    }
  }

  Future<void> _rename(BuildContext context, ChatSession session) async {
    final named = await showSelectableDialog<String>(context: context, builder: (_) => _RenameDialog(session.title));
    if (named != null) widget.store.rename(session, named);
  }

  @override
  Widget build(BuildContext context) {
    final store = widget.store;
    return Material(
      color: context.shellLook.rail,
      child: Column(children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(18, 18, 10, 6),
          child: Align(
            alignment: Alignment.centerLeft,
            child: Row(mainAxisSize: MainAxisSize.min, children: [
              CanoaMark(color: context.chatLook.accent),
              const SizedBox(width: 10),
              const Text(Brand.name, softWrap: false, style: TextStyle(fontSize: 22, fontWeight: FontWeight.w700)),
            ]),
          ),
        ),
        _NavEntry(
          icon: Icons.add_comment_outlined,
          label: 'New session',
          hint: chordLabel('N'),
          onTap: () {
            widget.onNewSession();
            _closeDrawer(context);
          },
        ),
        _NavEntry(
          icon: Icons.search,
          label: 'Search',
          hint: chordLabel('K'),
          onTap: () {
            _closeDrawer(context);
            widget.onSearch();
          },
        ),
        const SizedBox(height: 6),
        const Divider(height: 1),
        Expanded(
          // The list is drawn again when its shape changes (who is in it, where, which is open); a row follows its own session.
          child: SelectedBuilder<List<Object?>>(
            listenable: Listenable.merge([store, _grouping]),
            select: _shape,
            builder: (context, _) => _list(context),
          ),
        ),
      ]),
    );
  }

  /// The groups to show, each with its key, label, sessions and whether it folds.
  List<({String key, String label, List<ChatSession> sessions, bool folds, String header})> _groups() => switch (_grouping.value) {
    SessionGrouping.status => [
      for (final MapEntry(key: group, value: sessions) in groupSessions(widget.store.listed).entries)
        (key: group.name, label: group.label, sessions: sessions, folds: group.folds, header: 'group ${group.name}'),
    ],
    SessionGrouping.workspace => [
      for (final group in groupByWorkspace(widget.store.listed))
        (key: group.key, label: group.label, sessions: group.sessions, folds: group.folds, header: 'workspace ${group.key}'),
    ],
  };

  /// What the list is made of, apart from what each row says of its own session: the groups and who is in each, the session shown,
  /// the minute the ages are counted at, and which conversations are open, which the earlier ones are the rest of.
  List<Object?> _shape() {
    final store = widget.store;
    return [
      _grouping.value,
      store.selectedId,
      store.ledger,
      widget.now().millisecondsSinceEpoch ~/ 60000,
      for (final group in _groups()) ...[group.key, group.label, group.folds, group.header, group.sessions.length, for (final session in group.sessions) session.id],
      for (final session in store.sessions) ...[session.peerId, session.remoteSessionId, session.status == SessionStatus.disconnected],
    ];
  }

  Widget _list(BuildContext context) {
    final store = widget.store;
    final selected = store.selected;
    final now = widget.now();
    final rows = <Object>[_GroupingBar(grouping: _grouping)];
    for (final group in _groups()) {
      // A folded group opens by itself for the session the person is in.
      final open = !group.folds || _opened.contains(group.key) || (selected != null && group.sessions.contains(selected));
      rows.add(group.folds
          ? _FoldHeader(
              key: ValueKey('header ${group.key}'),
              id: group.key,
              label: group.label,
              count: group.sessions.length,
              open: open,
              onTap: () => setState(() => _opened.contains(group.key) ? _opened.remove(group.key) : _opened.add(group.key)),
            )
          : _GroupHeader(key: ValueKey(group.header), label: group.label, count: group.sessions.length));
      if (open) rows.addAll(group.sessions);
    }
    Key? keyOf(Object row) => row is ChatSession ? ValueKey('row ${row.id}') : (row as Widget).key;
    final indexes = {for (final (index, row) in rows.indexed) ?keyOf(row): index};
    return NotificationListener<ScrollEndNotification>(
      onNotification: (_) {
        if (_scroll.hasClients) widget.onScroll?.call(_scroll.offset, end: true);
        return false;
      },
      child: CustomScrollView(
        controller: _scroll,
        slivers: [
          const SliverToBoxAdapter(child: SizedBox(height: 4)),
          SliverList.builder(
            itemCount: rows.length,
            findChildIndexCallback: (key) => indexes[key],
            itemBuilder: (_, index) {
              final row = rows[index];
              if (row is! ChatSession) return row as Widget;
              return _SessionRow(
                key: keyOf(row),
                store: store,
                session: row,
                active: row.id == store.selectedId,
                now: now,
                touch: widget.touch ?? _touchPlatform,
                asks: widget.asks,
                onOpen: () {
                  if (widget.opensInWindow && widget.onOpenWindow != null && !row.isDraft) {
                    unawaited(_openWindow(context, row));
                    return;
                  }
                  store.select(row.id);
                  _closeDrawer(context);
                },
                onRename: () => unawaited(_rename(context, row)),
                onFork: () {
                  store.fork(row);
                  _closeDrawer(context);
                },
                onClose: () => unawaited(widget.onClose(row)),
                onOpenWindow: widget.onOpenWindow == null || row.isDraft ? null : () => unawaited(_openWindow(context, row)),
              );
            },
          ),
          if (store.ledger case final ledger?)
            LedgerList(ledger: ledger, store: store, onReopen: widget.onReopen, running: widget.running, onAttach: widget.onAttach),
          const SliverToBoxAdapter(child: SizedBox(height: 8)),
        ],
      ),
    );
  }
}

/// The line above the list: the menu that chooses how the sessions are grouped.
class _GroupingBar extends StatelessWidget {
  const _GroupingBar({required this.grouping});

  final ValueNotifier<SessionGrouping> grouping;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(18, 0, 8, 0),
    child: Row(children: [
      const Spacer(),
      PopupMenuButton<SessionGrouping>(
        tooltip: 'Group sessions',
        icon: const Icon(Icons.filter_list, size: 18),
        padding: EdgeInsets.zero,
        iconSize: 18,
        constraints: const BoxConstraints(minWidth: 160),
        initialValue: grouping.value,
        onSelected: (value) => grouping.value = value,
        itemBuilder: (_) => [
          for (final value in SessionGrouping.values)
            CheckedPopupMenuItem(value: value, checked: value == grouping.value, child: Text(value.label)),
        ],
      ),
    ]),
  );
}

/// A shortcut as the person reads it on this platform: "Ctrl+N", or "⌘N" on a Mac.
String chordLabel(String key) => defaultTargetPlatform == TargetPlatform.macOS ? '⌘$key' : 'Ctrl+$key';

class _NavEntry extends StatelessWidget {
  const _NavEntry({required this.icon, required this.label, required this.onTap, this.hint});

  final IconData icon;
  final String label;
  final String? hint;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final look = context.chatLook;
    return Tooltip(
      message: label,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 8),
        child: ListTile(
          dense: true,
          visualDensity: const VisualDensity(vertical: -2),
          shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(10)),
          leading: Icon(icon, size: 20),
          horizontalTitleGap: 8,
          title: Text(label, maxLines: 1, overflow: TextOverflow.ellipsis),
          trailing: hint == null ? null : Text(hint!, style: TextStyle(color: look.muted, fontSize: 11)),
          onTap: onTap,
        ),
      ),
    );
  }
}

class _GroupHeader extends StatelessWidget {
  const _GroupHeader({super.key, required this.label, required this.count});

  final String label;
  final int count;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(18, 10, 12, 2),
    child: Text(
      label,
      style: TextStyle(color: context.chatLook.muted, fontSize: 12, fontWeight: FontWeight.w600),
    ),
  );
}

/// A group folded away, as "Settled 3 ›": it opens on a tap.
class _FoldHeader extends StatelessWidget {
  const _FoldHeader({super.key, required this.id, required this.label, required this.count, required this.open, required this.onTap});

  final String id, label;
  final int count;
  final bool open;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => InkWell(
    key: ValueKey('fold $id'),
    onTap: onTap,
    child: Padding(
      padding: const EdgeInsets.fromLTRB(18, 10, 12, 4),
      child: Row(children: [
        Text(
          '$label $count',
          style: TextStyle(color: context.chatLook.muted, fontSize: 12, fontWeight: FontWeight.w600),
        ),
        const SizedBox(width: 2),
        Icon(open ? Icons.expand_more : Icons.chevron_right, size: 16, color: context.chatLook.muted),
      ]),
    ),
  );
}

/// One session: its title on a line; under it its state as an icon and a word, then its branch or workspace, its agent and how
/// long ago it was last active. A menu holds what can be done to it.
class _SessionRow extends StatefulWidget {
  const _SessionRow({
    super.key,
    required this.store,
    required this.session,
    required this.active,
    required this.now,
    required this.touch,
    required this.onOpen,
    required this.onRename,
    required this.onFork,
    required this.onClose,
    this.onOpenWindow,
    this.asks,
  });

  final AsksFeature? asks;
  final SessionStore store;
  final ChatSession session;
  final bool active;
  final DateTime now;
  final bool touch;
  final VoidCallback onOpen, onRename, onFork, onClose;

  /// Null where the session cannot be shown in a window of its own.
  final VoidCallback? onOpenWindow;

  @override
  State<_SessionRow> createState() => _SessionRowState();
}

/// What a row says of its session, and so what it follows: it is drawn again when one of these changes and not otherwise.
typedef _RowView = ({
  String title,
  String agent,
  AgentSource? source,
  bool pinned,
  bool archived,
  SessionKind kind,
  String? cwd,
  RowState state,
  bool bypass,
  String? location,
  String age,
  int forYou,
});

class _SessionRowState extends State<_SessionRow> {
  final MenuController _menu = MenuController();
  bool _hover = false, _menuOpen = false;

  _RowView _view() {
    final session = widget.session;
    return (
      title: session.title,
      agent: session.agent,
      source: session.source,
      pinned: session.pinned,
      archived: session.archived,
      kind: session.kind,
      cwd: session.cwd,
      state: rowStateOf(session),
      bypass: widget.store.inBypass(session),
      location: locationOf(session),
      age: ageLabel(widget.now, session.lastActivity),
      forYou: switch (session.remoteSessionId) {
        final remote? => widget.asks?.model.dueCount(remote) ?? 0,
        null => 0,
      },
    );
  }


  /// Closes the menu, then runs an item of it once the menu is gone from the tree.
  VoidCallback _do(VoidCallback action) => () {
    _menu.close();
    WidgetsBinding.instance.addPostFrameCallback((_) => action());
    WidgetsBinding.instance.ensureVisualUpdate();
  };

  List<Widget> _items(_RowView view) {
    final session = widget.session;
    final actions = <(String, IconData, SingleActivator?, VoidCallback)>[
      (view.pinned ? 'Unpin' : 'Pin', view.pinned ? Icons.push_pin : Icons.push_pin_outlined,
        const SingleActivator(LogicalKeyboardKey.keyP), () => widget.store.setPinned(session, !session.pinned)),
      ('Rename', Icons.edit_outlined, const SingleActivator(LogicalKeyboardKey.keyR), widget.onRename),
      ('New session like this', Icons.call_split, const SingleActivator(LogicalKeyboardKey.keyF), widget.onFork),
      if (widget.onOpenWindow != null) (context.t('window.open'), Icons.open_in_new, const SingleActivator(LogicalKeyboardKey.keyW), widget.onOpenWindow!),
      (view.archived ? 'Unarchive' : 'Archive', Icons.inventory_2_outlined,
        const SingleActivator(LogicalKeyboardKey.keyA), () => widget.store.setArchived(session, !session.archived)),
      ('Close', Icons.close, const SingleActivator(LogicalKeyboardKey.keyC), widget.onClose),
    ];
    // The keys work while the menu is open, which is when this is built; none of them is a shortcut of the app.
    return [
      _MenuKeys(
          // Deferred: closing the menu disposes the node that is handling this key.
          keys: {
            for (final (_, _, key, action) in actions)
              key!.trigger: () {
                WidgetsBinding.instance.addPostFrameCallback((_) => _do(action)());
                WidgetsBinding.instance.ensureVisualUpdate();
              },
          },
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            if (view.kind == SessionKind.chat)
              const _MenuFact(label: 'Kind', value: 'Chat')
            else if (view.cwd case final cwd? when cwd.isNotEmpty)
              _MenuFact(label: 'Workspace', value: cwd),
            for (final (label, icon, key, action) in actions)
              MenuItemButton(
                leadingIcon: Icon(icon, size: 18),
                shortcut: key,
                onPressed: _do(action),
                child: Text(label),
              ),
          ]),
      ),
    ];
  }

  Widget _stateMark(BuildContext context, RowState state) {
    final scheme = Theme.of(context).colorScheme;
    final muted = context.chatLook.muted;
    return switch (state) {
      RowState.needsYou => Tooltip(message: state.word(AppText.of(context)), child: Icon(Icons.front_hand_outlined, size: 14, color: scheme.error)),
      RowState.working || RowState.starting => Tooltip(
        message: state.word(AppText.of(context)),
        child: const SizedBox.square(dimension: 12, child: CircularProgressIndicator(strokeWidth: 2)),
      ),
      RowState.waiting => Tooltip(message: 'Waiting on subagents', child: Icon(Icons.hourglass_top, size: 14, color: muted)),
      RowState.failed => Tooltip(message: 'The last turn failed', child: Icon(Icons.error_outline, size: 14, color: scheme.error)),
      RowState.done => Tooltip(message: 'New since you looked', child: Icon(Icons.circle, size: 10, color: scheme.primary)),
      RowState.offline => Icon(Icons.cloud_off_outlined, size: 14, color: muted),
      RowState.preview => Icon(Icons.visibility_outlined, size: 14, color: muted),
      RowState.fresh => Icon(Icons.edit_outlined, size: 14, color: muted),
      RowState.idle => Icon(Icons.check, size: 14, color: muted),
    };
  }

  @override
  Widget build(BuildContext context) => SelectedBuilder<_RowView>(listenable: _followed(), select: _view, builder: _content);

  /// The store, and the asks where there are any; the same object while both stay.
  Listenable _followed() {
    final asks = widget.asks;
    if (asks == null) return widget.store;
    if (_follows?.$1 != (widget.store, asks)) _follows = ((widget.store, asks), Listenable.merge([widget.store, asks.model.listenable]));
    return _follows!.$2;
  }

  ((SessionStore, AsksFeature), Listenable)? _follows;

  Widget _content(BuildContext context, _RowView view) {
    final chat = context.chatLook;
    final state = view.state;
    final stateColor = switch (state) {
      RowState.needsYou || RowState.failed => Theme.of(context).colorScheme.error,
      RowState.done => Theme.of(context).colorScheme.primary,
      _ => chat.muted,
    };
    final where = [
      if (view.bypass) 'Bypass',
      view.location,
      view.agent,
    ].nonNulls.join(' · ');
    final showMenu = _hover || widget.active || _menuOpen || widget.touch;
    return MenuAnchor(
      controller: _menu,
      onOpen: () => setState(() => _menuOpen = true),
      onClose: () => setState(() => _menuOpen = false),
      menuChildren: _items(view),
      child: MouseRegion(
        onEnter: (_) => setState(() => _hover = true),
        onExit: (_) => setState(() => _hover = false),
        child: GestureDetector(
          behavior: HitTestBehavior.deferToChild,
          onSecondaryTapUp: (details) => _menu.open(position: details.localPosition),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 1),
            child: ListTile(
              dense: true,
              selected: widget.active,
              selectedTileColor: context.shellLook.selected,
              shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(10)),
              contentPadding: const EdgeInsets.only(left: 12, right: 2),
              title: Row(children: [
                if (view.source != null) ...[SourceMark.of(view.source, size: 14), const SizedBox(width: 6)],
                Expanded(child: Text(view.title, maxLines: 1, overflow: TextOverflow.ellipsis)),
                // Quiet, and apart from the state: a session that waits for no answer goes on working.
                if (view.forYou > 0)
                  Padding(
                    padding: const EdgeInsets.only(left: 4),
                    child: Tooltip(
                      message: context.t('asks.count', {'n': view.forYou}),
                      excludeFromSemantics: true,
                      child: Icon(Icons.inbox_outlined, key: const Key('row-for-you'), size: 13, color: chat.muted, semanticLabel: context.t('asks.count', {'n': view.forYou})),
                    ),
                  ),
                if (view.pinned) Icon(Icons.push_pin, size: 12, color: chat.muted),
              ]),
              subtitle: Row(children: [
                _stateMark(context, state),
                const SizedBox(width: 5),
                Flexible(child: Text(state.word(AppText.of(context)), maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: stateColor, fontSize: 12))),
                Expanded(
                  child: Text(' · $where', maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: chat.muted, fontSize: 12)),
                ),
                // The age stays whole: the agent's name is what gives way when the column is narrow.
                Text(' · ${view.age}', maxLines: 1, style: TextStyle(color: chat.muted, fontSize: 12)),
              ]),
              trailing: showMenu
                  ? IconButton(
                      tooltip: 'Session actions',
                      iconSize: 18,
                      visualDensity: VisualDensity.compact,
                      icon: const Icon(Icons.more_horiz),
                      onPressed: () => _menu.isOpen ? _menu.close() : _menu.open(),
                    )
                  : const SizedBox(width: 34),
              onTap: widget.onOpen,
            ),
          ),
        ),
      ),
    );
  }
}

/// A fact about the session at the top of its menu, which the row is too narrow to show whole.
class _MenuFact extends StatelessWidget {
  const _MenuFact({required this.label, required this.value});

  final String label, value;

  @override
  Widget build(BuildContext context) => ConstrainedBox(
    constraints: const BoxConstraints(maxWidth: 300),
    child: Padding(
      padding: const EdgeInsets.fromLTRB(16, 8, 16, 8),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
        Text(label, style: TextStyle(color: context.chatLook.muted, fontSize: 11)),
        Text(value, style: const TextStyle(fontSize: 12), softWrap: true),
      ]),
    ),
  );
}

/// Takes the keyboard focus while the row's menu is open, and runs the action of the key pressed.
class _MenuKeys extends StatefulWidget {
  const _MenuKeys({required this.keys, required this.child});

  final Map<LogicalKeyboardKey, VoidCallback> keys;
  final Widget child;

  @override
  State<_MenuKeys> createState() => _MenuKeysState();
}

class _MenuKeysState extends State<_MenuKeys> {
  late final FocusNode _focus = FocusNode(debugLabel: 'session menu', onKeyEvent: (node, event) {
    final action = event is KeyDownEvent ? widget.keys[event.logicalKey] : null;
    if (action == null) return KeyEventResult.ignored;
    action();
    return KeyEventResult.handled;
  });

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _focus.requestFocus();
    });
  }

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Focus(focusNode: _focus, child: widget.child);
}

/// Asks for a session's name; answers it, or nothing when cancelled.
class _RenameDialog extends StatefulWidget {
  const _RenameDialog(this.title);

  final String title;

  @override
  State<_RenameDialog> createState() => _RenameDialogState();
}

class _RenameDialogState extends State<_RenameDialog> {
  late final TextEditingController _input = TextEditingController(text: widget.title);

  @override
  void dispose() {
    _input.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: const Text('Rename session'),
    content: TextField(
      key: const Key('rename-session'),
      controller: _input,
      autofocus: true,
      decoration: const InputDecoration(labelText: 'Name'),
      onSubmitted: (value) => Navigator.pop(context, value),
    ),
    actions: [
      TextButton(onPressed: () => Navigator.pop(context), child: const Text('Cancel')),
      FilledButton(onPressed: () => Navigator.pop(context, _input.text), child: const Text('Rename')),
    ],
  );
}
