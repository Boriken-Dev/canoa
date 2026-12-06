import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../l10n/app_text.dart';
import '../popout/item_terminal.dart';
import '../popout/item_windows.dart';
import '../popout/popout_window.dart' show PopoutItem;
import '../session_store.dart';
import '../shell/surface.dart';
import 'terminal_clipboard.dart';
import 'terminal_controller.dart';
import 'terminal_panel.dart';
import 'terminal_surface.dart';

export 'terminal_panel.dart' show TerminalPanel;
export 'terminal_section_view.dart' show TerminalIndex, TerminalMain;
export '../popout/terminal_window.dart' show TerminalWindow;

/// The terminal as the web build loads it on first use: the shells, the emulator that draws them and their windows. The rest of the
/// app reaches it only through [TerminalImpl] and [TerminalWorkspaceHandle], which `terminal_surface.dart` declares.
TerminalImpl terminalImpl() => const _Impl();

final class _Impl implements TerminalImpl {
  const _Impl();

  @override
  TerminalWorkspaceHandle makeWorkspace({required TerminalHost host, String? cwd, String? shell, required TerminalClipboard clipboard}) =>
      TerminalWorkspace(host: host, cwd: cwd, shell: shell, clipboard: clipboard);

  @override
  List<SurfaceAction> actions(TerminalSurface surface, BuildContext context, ChatSession session, SurfaceController controller) {
    final workspace = terminalShellsOf(controller);
    final tab = workspace?.active;
    if (workspace == null || tab == null) return const [];
    final pane = workspace.focused;
    final env = SurfaceEnvironment.maybeOf(context);
    final attach = env?.onAttachText;
    return [
      SurfaceAction(id: 'split', label: 'Split: a second shell beside this one', enabled: tab.panes.length < 2 && !workspace.full, run: (_) => workspace.split(tab)),
      SurfaceAction(id: 'rename', label: 'Rename the tab', run: (context) => unawaited(renameTerminalTab(context, workspace, tab))),
      if (env?.windows case final windows? when windows.available)
        if (workspace.inWindow)
          SurfaceAction(id: 'window', label: context.t('window.terminal_back'), run: (_) => unawaited(windows.close(TerminalSurface.windowKey(session))))
        else
          SurfaceAction(id: 'window', label: context.t('window.open'), run: (context) => unawaited(surface.openInWindow(context, session, controller))),
      if (pane != null) ...[
        SurfaceAction(id: 'copy', label: 'Copy the selected text', enabled: pane.selection != null, run: (context) => unawaited(copyFromTerminal(context, pane))),
        SurfaceAction(id: 'paste', label: 'Paste into the shell', run: (context) => unawaited(pasteIntoTerminal(context, pane))),
      ],
      if (attach != null && pane != null) ...[
        SurfaceAction(
          id: 'attach selection',
          label: 'Attach the selected text to your message',
          enabled: pane.selectedText != null,
          run: (_) => attach('terminal selection.txt', pane.selectedText!),
        ),
        SurfaceAction(
          id: 'attach output',
          label: 'Attach the last output to your message',
          run: (_) {
            final text = pane.lastOutput();
            if (text != null) attach('terminal output.txt', text);
          },
        ),
      ],
    ];
  }

  @override
  Future<void> openInWindow(TerminalSurface surface, BuildContext context, ChatSession session, SurfaceController controller) async {
    final env = SurfaceEnvironment.maybeOf(context);
    final windows = env?.windows;
    final workspace = surface.shellsFor(controller, session);
    if (env == null || windows == null || workspace == null) return;
    final key = TerminalSurface.windowKey(session);
    // Ending the shells ends their window.
    if (controller.data['window release'] == null) {
      controller.data['window release'] = true;
      controller.onRelease(() => windows.close(key));
    }
    workspace.inWindow = true;
    await showItemWindow(
      context,
      windows,
      key: key,
      session: session.id,
      title: _windowTitle(workspace, session),
      titleOf: () => _windowTitle(workspace, session),
      changes: Listenable.merge([workspace, env.store]),
      builder: (_) => TerminalPanel(workspace: workspace, window: true, focusOnMount: true),
      onClosed: () => workspace.inWindow = false,
      item: PopoutItem(PopoutItem.terminal, {'lang': AppText.of(context).language}),
      serve: (link) => serveTerminal(workspace, link),
    );
    // A window that could not open leaves the screens where they were.
    if (!windows.isOpen(key)) workspace.inWindow = false;
  }

  static String _windowTitle(TerminalWorkspace workspace, ChatSession session) => '${workspace.active?.name ?? 'Terminal'}: ${session.title}';

  @override
  Widget build(TerminalSurface surface, BuildContext context, ChatSession session, SurfaceController controller) {
    final workspace = surface.shellsFor(controller, session);
    if (workspace == null) return const Center(child: Text('This host offers no terminal.'));
    final windows = SurfaceEnvironment.maybeOf(context)?.windows;
    final VoidCallback? back = windows == null ? null : () => unawaited(windows.close(TerminalSurface.windowKey(session)));
    return TerminalPanel(workspace: workspace, showToolbar: false, onBringBack: back);
  }
}
