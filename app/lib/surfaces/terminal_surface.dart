import 'dart:async';

import 'package:caney/shell.dart' show DeferredPart, DeferredView;
import 'package:material_ui/material_ui.dart';

import '../session_store.dart';
import '../shell/panel_tabs.dart' show PanelShows, PanelTabKind;
import '../shell/surface.dart';
import 'files_surface.dart' show FilesSurface;
import 'terminal_clipboard.dart';
import 'terminal_host.dart';
import 'terminal_kit.dart' deferred as kit;

export 'terminal_host.dart' show TerminalAccess, TerminalOnHost, TerminalRefused;

/// The shells open for one conversation or one folder of the Terminal section, as what is outside the terminal's own library asks of
/// them. The shells, their screens and the emulator behind them live in a library the web build loads when a terminal is first opened,
/// so the app reaches them through this interface and never names their classes.
abstract interface class TerminalWorkspaceHandle implements Listenable {
  /// The most shells open at once in one conversation; the host holds 8 to a link.
  static const limit = 8;

  /// How many shells are open, and how many of them are starting or running.
  int get shells;
  int get runningShells;

  /// Whether no more shells can be opened.
  bool get full;

  /// Whether no tab is left.
  bool get isEmpty;

  /// The shells as the panel's tabs: one each, with a count of the shells running in it.
  List<SurfaceTab> surfaceTabs();

  /// A tab with a new shell, which becomes the one shown; false at [limit] or once released. [shell] is the id of one the host listed.
  bool openTab({String? shell});

  /// Shows [tab], one of the tabs this workspace made.
  void activateTab(Object tab);

  /// Types [command] into the shell the keyboard is in, without pressing Enter.
  void type(String command);

  /// Everything the Terminal section's index draws from: the workspace and each of its shells.
  Listenable get changes;

  /// Ends every shell, which the host then no longer holds.
  Future<void> release();

  void dispose();
}

/// What the terminal's library offers the surface once it is loaded (`terminal_kit.dart`).
abstract interface class TerminalImpl {
  /// A workspace on [host] in [cwd] whose tabs run [shell], with no tab yet.
  TerminalWorkspaceHandle makeWorkspace({required TerminalHost host, String? cwd, String? shell, required TerminalClipboard clipboard});

  List<SurfaceAction> actions(TerminalSurface surface, BuildContext context, ChatSession session, SurfaceController controller);

  Future<void> openInWindow(TerminalSurface surface, BuildContext context, ChatSession session, SurfaceController controller);

  Widget build(TerminalSurface surface, BuildContext context, ChatSession session, SurfaceController controller);
}

/// An interactive shell on the host the session runs on, in the session's workspace, in tabs with a second shell beside any of
/// them. Hiding it or moving it to the other panel leaves the shells running; closing the surface ends them. Nothing a shell prints
/// reaches the agent: the person attaches a selection or the last output to their own message.
///
/// What it draws and runs is in `terminal_kit.dart`, a deferred library: [load] fetches it (the web build keeps the emulator out of
/// the file the page starts with), and opening a shell, its actions and its view wait for that.
class TerminalSurface extends WorkSurface {
  const TerminalSurface(this.accessFor, {this.kinds, this.clipboard = const SystemTerminalClipboard()});

  static const surfaceId = 'terminal';

  /// The kinds of terminal tab the host lists (an extension's names a shell of its own); the host's own is the surface itself.
  final List<PanelTabKind> Function()? kinds;

  /// The clipboard the shells copy to and paste from.
  final TerminalClipboard clipboard;

  /// What the host [session] runs on offers; null when it offers nothing to this app and the surface is not listed.
  final TerminalAccess? Function(ChatSession session) accessFor;

  static TerminalImpl? _loaded;
  static DeferredPart? _part;
  static Future<TerminalImpl>? _loading;

  /// Whether the terminal's library is in.
  static bool get isLoaded => _loaded != null;

  /// Loads the terminal's library, once, and answers what it offers. A failed load is tried again by the next call.
  static Future<TerminalImpl> load() {
    final loaded = _loaded;
    if (loaded != null) return Future.value(loaded);
    return _loading ??= kit.loadLibrary().then<TerminalImpl>((_) => _loaded = kit.terminalImpl()).whenComplete(() => _loading = null);
  }

  /// Puts the surface back to before the library was loaded, so a test can see what it does until then.
  @visibleForTesting
  static void forget() {
    _loaded = null;
    _part = null;
    _loading = null;
  }

  /// Loads the terminal's library without a surface at hand, as the web build's idle prefetch does.
  static Future<void> prefetch() => load();

  @override
  String get id => surfaceId;
  @override
  String get title => 'Terminal';
  @override
  IconData get icon => Icons.terminal;
  @override
  List<SurfaceSlot> get placements => const [SurfaceSlot.bottom, SurfaceSlot.right];

  @override
  bool available(ChatSession session) => accessFor(session) != null;

  static const _key = 'terminal workspace';

  /// The workspace already opened on [controller], or null if no shell has been opened yet.
  static TerminalWorkspaceHandle? openWorkspace(SurfaceController controller) {
    if (controller.data[_key] case final TerminalWorkspaceHandle made) return made;
    return null;
  }

  /// The shells of [controller]'s surface for [session], made with a first one (running [firstShell], the host's own choice when
  /// null) the first time; null where the host offers none, and while the terminal's library is not in ([load] first).
  TerminalWorkspaceHandle? workspaceFor(SurfaceController controller, ChatSession session, {String? firstShell}) {
    if (openWorkspace(controller) case final made?) return made;
    final impl = _loaded;
    if (impl == null) return null;
    if (accessFor(session) case TerminalOnHost(:final host)) {
      final made = impl.makeWorkspace(host: host, cwd: FilesSurface.workspaceOf(session), shell: null, clipboard: clipboard)..openTab(shell: firstShell);
      controller.data[_key] = made;
      controller.onRelease(made.release);
      return made;
    }
    return null;
  }

  /// The key of the window that shows [session]'s shells.
  static String windowKey(ChatSession session) => 'terminal:${session.id}';

  /// Shows [session]'s shells in a window of their own, or brings that window forward. The shells stay the surface's: the window is
  /// another place to draw them, and closing it leaves them running, while closing the surface ends them and closes the window.
  Future<void> openInWindow(BuildContext context, ChatSession session, SurfaceController controller) async {
    final impl = await load();
    if (!context.mounted) return;
    await impl.openInWindow(this, context, session, controller);
  }

  /// The shells are the panel's own tabs, so the panel has one tab bar and the shells have none of their own.
  @override
  List<SurfaceTab> tabs(ChatSession session, SurfaceController controller) => workspaceFor(controller, session)?.surfaceTabs() ?? const [];

  @override
  Listenable? tabsChanged(ChatSession session, SurfaceController controller) => workspaceFor(controller, session) ?? controller;

  @override
  String? badge(ChatSession session, SurfaceController controller) {
    final running = openWorkspace(controller)?.runningShells ?? 0;
    return running > 0 ? '$running' : null;
  }

  @override
  Listenable? badgeChanged(ChatSession session, SurfaceController controller) => openWorkspace(controller) ?? controller;

  @override
  List<SurfaceAction> actions(BuildContext context, ChatSession session, SurfaceController controller) {
    final impl = _loaded;
    return impl == null ? const [] : impl.actions(this, context, session, controller);
  }

  /// The new-shell entries: the host's own choice, then each shell the host lists, then the tab kinds an extension names a shell for.
  /// They are offered whether or not a terminal is open, since each opens a new shell.
  @override
  Future<List<NewTab>> newTabs(ChatSession session, SessionSurfaces surfaces) async {
    if (accessFor(session) is! TerminalOnHost) return const [];
    final TerminalOnHost(:host) = accessFor(session)! as TerminalOnHost;
    final open = surfaces.find(id);
    final full = open == null ? false : openWorkspace(open.controller)?.full ?? false;
    NewTab entry(String label, IconData icon, String? shell) => NewTab(
      label: label,
      icon: icon,
      enabled: !full,
      openWindow: (context) async {
        final opened = surfaces.find(id);
        if (opened != null) await openInWindow(context, session, opened.controller);
      },
      open: (slot) {
        void make() {
          final existing = surfaces.find(id);
          if (existing == null) {
            surfaces.openSurface(this, slot, (controller) => workspaceFor(controller, session, firstShell: shell));
          } else {
            surfaces.openSurface(this, slot);
            workspaceFor(existing.controller, session)?.openTab(shell: shell);
          }
        }

        // Once the library is in a choice acts at once; the first one waits for it.
        if (isLoaded) {
          make();
        } else {
          unawaited(load().then((_) => make()));
        }
      },
    );
    final listed = [for (final each in kinds?.call() ?? const <PanelTabKind>[]) if (each.shows == PanelShows.terminal) each];
    final own = listed.where((each) => each.id == surfaceId).firstOrNull;
    final shells = await host.shells();
    final label = own?.title ?? title;
    return [
      entry(label, own?.iconData ?? icon, own?.shell),
      for (final shell in shells) entry('$label: ${shell.label}', own?.iconData ?? icon, shell.id),
      for (final each in listed)
        if (each.id != surfaceId) entry(each.title, each.iconData, each.shell),
    ];
  }

  @override
  Widget build(BuildContext context, ChatSession session, SurfaceController controller) {
    if (accessFor(session) case TerminalRefused(:final reason)) {
      return Center(child: Padding(padding: const EdgeInsets.all(16), child: Text(reason, key: const ValueKey('terminal refused'), textAlign: TextAlign.center)));
    }
    final impl = _loaded;
    if (impl != null) return impl.build(this, context, session, controller);
    return DeferredView(part: _part ??= DeferredPart(load), builder: (context) => _loaded!.build(this, context, session, controller));
  }
}
