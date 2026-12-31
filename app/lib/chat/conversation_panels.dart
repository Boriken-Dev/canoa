import 'dart:async';
import 'dart:convert' show utf8;

import 'package:caney/shell.dart' show NoticeKind, PanelFocus, PanelPlacement, PanelSlot, ShellFrame, ShellNotices, ShellPanel;
import 'package:material_ui/material_ui.dart';

import '../files/workspace_file_drag.dart';
import '../l10n/app_text.dart';
import '../session_store.dart';
import '../shell/app_palette.dart' show ConversationHandle;
import '../shell/canoa_layout.dart';
import '../shell/shell.dart' show PanelInWindow;
import '../shell/surface.dart';
import '../shell/work_panel.dart';
import '../surfaces/files_surface.dart';
import '../surfaces/terminal_surface.dart';
import '../usage/spend_model.dart' show SpendRow;
import 'composer.dart' show pictureRefusal;
import 'run_in_terminal.dart' show pathForPrompt;
import 'session_watch.dart' show SessionWatches;

/// The surfaces of the conversation shown, as the conversations section's right and bottom panels: which the frame draws, what
/// opens one of them, and the environment they are drawn in.
final class ConversationPanels {
  ConversationPanels({required this.store, required this.surfaces, required this.layout, required this.handle});

  final SessionStore store;
  final WorkSurfaces surfaces;
  final CanoaLayout layout;
  final ConversationHandle handle;

  /// Whether a new session's start screen stands for no conversation yet, as it does without an agent.
  bool noAgent = false;
  Future<SpendRow?> Function(String sessionId)? sessionSpend;
  SessionWatches? sessionWatches;

  /// The conversation the panels are of: the one shown, if it is one yet.
  ChatSession? get session {
    final chosen = store.selected;
    return chosen != null && noAgent && chosen.isDraft && !store.isStarting(chosen) ? null : chosen;
  }

  static SurfaceSlot slotOf(PanelSlot slot) => slot == PanelSlot.right ? SurfaceSlot.right : SurfaceSlot.bottom;

  static PanelSlot panelOf(SurfaceSlot slot) => slot == SurfaceSlot.right ? PanelSlot.right : PanelSlot.bottom;

  /// Whether the panel in [slot] has anything for the conversation shown: a surface offered, or one open there.
  bool has(PanelSlot slot) => session != null && surfaces.offers(session!, slotOf(slot));

  /// What tells the layout which panels have anything to show.
  late final PanelOffers offers = (changes: _changes, has: has);
  late final _changes = _Changes(this);

  void dispose() => _changes.dispose();

  FilesSurface? filesSurface(ChatSession session) {
    final surface = surfaces.registry.whereType<FilesSurface>().firstOrNull;
    return surface != null && surface.available(session) ? surface : null;
  }

  TerminalSurface? terminalSurface(ChatSession session) {
    final surface = surfaces.registry.whereType<TerminalSurface>().firstOrNull;
    return surface != null && surface.accessFor(session) is TerminalOnHost ? surface : null;
  }

  /// The shells open for [session], if its Terminal surface has made any.
  TerminalWorkspaceHandle? terminalWorkspace(ChatSession session) {
    final open = surfaces.of(session.id).find(TerminalSurface.surfaceId);
    return open == null ? null : TerminalSurface.openWorkspace(open.controller);
  }

  /// Opens [id] and brings its panel into view, without closing it when it is already active.
  void openSurface(ChatSession session, String id) {
    final surface = surfaces.registry.where((each) => each.id == id && each.available(session)).firstOrNull;
    if (surface == null) return;
    store.refreshGit(session);
    layout.showPanel(panelOf(surfaces.of(session.id).openSurface(surface).slot));
  }

  /// Opens [id], or hides its panel when it is already what that panel shows.
  void toggleSurface(BuildContext context, ChatSession session, String id) {
    final surface = surfaces.registry.where((each) => each.id == id).firstOrNull;
    if (surface == null) return;
    final mine = surfaces.of(session.id);
    final open = mine.find(id);
    final slot = panelOf(open?.slot ?? surface.placements.first);
    if (open != null && layout.panelOpen(slot) && ShellFrame.of(context).focus != PanelFocus.main && identical(mine.activeIn(slotOf(slot)), open)) {
      layout.setPanelOpen(slot, false);
      return;
    }
    store.refreshGit(session);
    mine.openSurface(surface);
    layout.showPanel(slot);
  }

  void openInFiles(ChatSession session, String path) {
    final surface = filesSurface(session);
    if (surface == null) return;
    final opened = surfaces.of(session.id).openSurface(surface, null, (controller) => controller.data[FilesSurface.revealKey] = FileReveal(path));
    layout.showPanel(panelOf(opened.slot));
  }

  Future<void> runInTerminal(ChatSession session, String command) async {
    final surface = terminalSurface(session);
    if (!TerminalSurface.isLoaded) await TerminalSurface.load();
    if (surface == null) return;
    final opened = surfaces.of(session.id).openSurface(surface);
    layout.showPanel(panelOf(opened.slot));
    surface.workspaceFor(opened.controller, session)?.type(command);
  }

  /// Puts [path] at the terminal's prompt, or says why not: a file's name is whatever who made it chose.
  void showPathInTerminal(BuildContext context, ChatSession session, String path) {
    final typed = pathForPrompt(path);
    if (typed != null) return unawaited(runInTerminal(session, typed));
    ShellNotices.maybeOf(context)?.show(context.t('files.terminal_refused'), kind: NoticeKind.error);
  }

  void attachText(BuildContext context, ChatSession session, String name, String text) {
    final notices = ShellNotices.maybeOf(context);
    final problem = store.addAttachment(session, name, utf8.encode(text), mimeType: 'text/plain');
    if (problem != null) notices?.show(problem, kind: NoticeKind.error);
  }

  Future<void> attachFile(BuildContext context, ChatSession session, WorkspaceFileDrag file) async {
    final notices = ShellNotices.maybeOf(context);
    final problem = await attachWorkspaceFile(store, session, file, unfit: pictureRefusal(context));
    if (problem != null) notices?.show(problem, kind: NoticeKind.error);
  }

  /// [child] under what the surfaces of [session] reach of the conversation.
  Widget environment(ChatSession session, Widget child) => _Environment(panels: this, session: session, child: child);

  /// The section's panel in [slot]: Canoa's tabs in its bar, the surface chosen under it.
  ShellPanel panel(BuildContext context, PanelSlot slot) {
    final right = slot == PanelSlot.right;
    return ShellPanel(
      title: context.t(right ? 'panel.right' : 'panel.bottom'),
      size: right ? CanoaLayout.rightDefault : CanoaLayout.bottomDefault,
      minSize: right ? CanoaLayout.rightMin : CanoaLayout.bottomMin,
      maxShare: right ? CanoaLayout.rightShare : CanoaLayout.bottomShare,
      underMain: !right,
      menu: () => switch (session) {
        final session? when context.mounted => workPanelMenu(context, slot: slotOf(slot), session: session, surfaces: surfaces.of(session.id), layout: layout),
        _ => const [],
      },
      header: (context, controls) => _Shown(
        panels: this,
        slot: slot,
        builder: (context, session, offered) {
          final frame = PanelInWindow.of(context) ? null : ShellFrame.of(context);
          final whole = frame?.placement(slot) == PanelPlacement.fullScreen;
          return WorkPanelBar(
            slot: slotOf(slot),
            session: session,
            surfaces: surfaces.of(session.id),
            offered: offered,
            controls: whole ? null : controls,
            onBack: whole ? () => frame?.closePanel(slot) : null,
          );
        },
      ),
      body: (context) => _Shown(
        panels: this,
        slot: slot,
        builder: (context, session, offered) => WorkPanelBody(slot: slotOf(slot), session: session, surfaces: surfaces.of(session.id), offered: offered),
      ),
    );
  }
}

/// What [ConversationPanels.has] may change with: the conversation shown, what it is offered, and what it has open.
class _Changes extends ChangeNotifier {
  _Changes(this.panels) {
    panels.store.addListener(_follow);
    panels.surfaces.addListener(notifyListeners);
    _follow();
  }

  final ConversationPanels panels;
  SessionSurfaces? _open;

  void _follow() {
    final open = switch (panels.session) {
      final session? => panels.surfaces.of(session.id),
      null => null,
    };
    if (!identical(open, _open)) {
      _open?.removeListener(notifyListeners);
      _open = open?..addListener(notifyListeners);
    }
    notifyListeners();
  }

  @override
  void dispose() {
    panels.store.removeListener(_follow);
    panels.surfaces.removeListener(notifyListeners);
    _open?.removeListener(notifyListeners);
    super.dispose();
  }
}

/// [builder] for the conversation shown and what its panel in [slot] could open, under the surfaces' environment; nothing while
/// there is no conversation.
class _Shown extends StatelessWidget {
  const _Shown({required this.panels, required this.slot, required this.builder});

  final ConversationPanels panels;
  final PanelSlot slot;
  final Widget Function(BuildContext context, ChatSession session, List<WorkSurface> offered) builder;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([panels.store, panels.surfaces]),
    builder: (context, _) {
      final session = panels.session;
      if (session == null) return const SizedBox.shrink();
      return panels.environment(
        session,
        Builder(builder: (context) => builder(context, session, panels.surfaces.availableFor(session, ConversationPanels.slotOf(slot)))),
      );
    },
  );
}

class _Environment extends StatelessWidget {
  const _Environment({required this.panels, required this.session, required this.child});

  final ConversationPanels panels;
  final ChatSession session;
  final Widget child;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: panels.surfaces.of(session.id),
    builder: (context, _) {
      final workspace = panels.terminalWorkspace(session);
      Widget env() => SurfaceEnvironment(
        store: panels.store,
        sessionSpend: panels.sessionSpend,
        sessionWatches: panels.sessionWatches,
        onComment: (text) => panels.handle.addText?.call(text),
        onAttachText: panels.store.canAttach(session) ? (name, text) => panels.attachText(context, session, name, text) : null,
        onAttachFile: panels.store.canAttach(session) ? (file) => panels.attachFile(context, session, file) : null,
        onShowInTerminal: panels.terminalSurface(session) == null ? null : (path) => panels.showPathInTerminal(context, session, path),
        onOpenInFiles: panels.filesSurface(session) == null ? null : (path) => panels.openInFiles(session, path),
        onOpenSurface: (id) => panels.openSurface(session, id),
        // In a panel's own window a surface is in a window already: a terminal or a file goes to one of its own from the main window.
        windows: PanelInWindow.of(context) ? null : panels.handle.windows,
        openShells: workspace?.shells ?? 0,
        runningShells: workspace?.runningShells ?? 0,
        onOpenChild: () {
          // A child conversation opens in the main view, which a panel over the whole window would hide.
          if (context.mounted && !PanelInWindow.of(context) && ShellFrame.of(context).placement(PanelSlot.right) == PanelPlacement.fullScreen) {
            panels.layout.setPanelOpen(PanelSlot.right, false);
          }
        },
        child: child,
      );
      return workspace == null ? env() : ListenableBuilder(listenable: workspace, builder: (context, _) => env());
    },
  );
}
