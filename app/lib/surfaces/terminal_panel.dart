import 'dart:async';

import 'package:caney/shell.dart' show KeptAlive, NoticeKind, ShellNotices, ShellTab, TabStrip, ToolButton;
import 'package:caney/web.dart' show viewDocument;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart';
import 'package:material_ui/material_ui.dart';
import 'package:xterm2/xterm.dart';

import '../l10n/app_text.dart';
import '../theme/look.dart';
import 'terminal_clipboard.dart';
import 'terminal_controller.dart';
import 'terminal_keys.dart';
import 'terminal_strip.dart';

/// The terminal's text: the bundled monospace font first, so a cell is as wide as every glyph drawn in it on any platform, then the
/// faces xterm lists for what it lacks (CJK, emoji, symbols).
const terminalTextStyle = TerminalStyle(
  fontSize: 13,
  fontFamily: 'Source Code Pro',
  fontFamilyFallback: [
    'Menlo',
    'Monaco',
    'Consolas',
    'Liberation Mono',
    'Courier New',
    'Noto Sans Mono CJK SC',
    'Noto Sans Mono CJK TC',
    'Noto Sans Mono CJK KR',
    'Noto Sans Mono CJK JP',
    'Noto Sans Mono CJK HK',
    'Noto Color Emoji',
    'Noto Sans Symbols',
    'monospace',
  ],
);

/// The terminal's tabs and screens. The shell the person chose (a new one, a split, another tab), and the panel when it is brought
/// in front, take the keyboard.
class TerminalPanel extends StatefulWidget {
  const TerminalPanel({super.key, required this.workspace, this.onAttachText, this.showToolbar = true, this.focusOnMount = false, this.window = false, this.onBringBack});

  /// Whether this is the panel of the window the shells were opened in, which draws them while [TerminalWorkspace.inWindow]; any
  /// other panel says where they are instead.
  final bool window;

  /// Brings the shells back from their window; null leaves the note without the button.
  final VoidCallback? onBringBack;

  final TerminalWorkspace workspace;
  final void Function(String name, String text)? onAttachText;

  /// Whether the panel draws its own bar of shells. A conversation's panel has one tab bar, which holds the shells, so it asks for
  /// none; the Terminal section has no other, so it keeps this one.
  final bool showToolbar;

  /// Whether the shell takes the keyboard when the panel is first drawn: true where drawing it is the person's choice (the Terminal
  /// section), false where it is also drawn when they move to another conversation.
  final bool focusOnMount;

  @override
  State<TerminalPanel> createState() => _TerminalPanelState();
}

class _TerminalPanelState extends State<TerminalPanel> {
  bool? _wasShown;

  TerminalWorkspace get workspace => widget.workspace;

  @override
  void initState() {
    super.initState();
    if (widget.focusOnMount) _takeKeyboard();
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final shown = KeptAlive.shownOf(context);
    if (shown && _wasShown == false) _takeKeyboard();
    _wasShown = shown;
  }

  /// Gives the keyboard to the focused shell once the frame is built, which is when a screen just chosen is drawn and can have it.
  void _takeKeyboard() => WidgetsBinding.instance.addPostFrameCallback((_) {
    if (mounted) workspace.focused?.focusNode.requestFocus();
  });

  Widget _toolbar(BuildContext context) {
    final active = workspace.active;
    final pane = workspace.focused;
    TerminalTab? tabOf(String id) => workspace.tabs.where((tab) => '${tab.id}' == id).firstOrNull;
    return Material(
      color: context.shellLook.bar,
      // A drag across the bar selects no tab's words.
      child: SelectionContainer.disabled(child: TabStrip(
      key: const ValueKey('terminal tabs'),
      label: context.t('terminal.shells'),
      tabs: [
        for (final tab in workspace.tabs) ShellTab(id: '${tab.id}', label: tab.name, icon: tab.panes.length > 1 ? Icons.vertical_split_outlined : Icons.terminal),
      ],
      selected: active == null ? null : '${active.id}',
      onSelect: (id) => switch (tabOf(id)) {
        final tab? => workspace.activate(tab),
        null => null,
      },
      onClose: (id) => switch (tabOf(id)) {
        final tab? => workspace.closeTab(tab),
        null => null,
      },
      onRename: (id, name) => switch (tabOf(id)) {
        final tab? => workspace.rename(tab, name),
        null => null,
      },
      onAdd: workspace.full ? null : workspace.newTab,
      addTooltip: workspace.full ? 'The host holds ${TerminalWorkspace.limit} shells at most' : 'New shell',
      trailing: [
        ToolButton(
          key: const ValueKey('terminal split'),
          icon: Icons.vertical_split_outlined,
          tooltip: 'Split: a second shell beside this one',
          onPressed: active == null || active.panes.length >= 2 || workspace.full ? null : () => workspace.split(active),
        ),
        if (pane != null) ...[
          ListenableBuilder(
            listenable: pane.view,
            builder: (context, _) => ToolButton(
              key: const ValueKey('terminal copy'),
              icon: Icons.content_copy_outlined,
              tooltip: 'Copy the selected text',
              onPressed: pane.selection == null ? null : () => unawaited(copyFromTerminal(context, pane)),
            ),
          ),
          ToolButton(
            key: const ValueKey('terminal paste'),
            icon: Icons.content_paste_outlined,
            tooltip: 'Paste into the shell',
            onPressed: () => unawaited(pasteIntoTerminal(context, pane)),
          ),
        ],
        if (widget.onAttachText != null && pane != null) ...[
          ListenableBuilder(
            listenable: pane.view,
            builder: (context, _) => ToolButton(
              key: const ValueKey('terminal attach selection'),
              icon: Icons.content_cut,
              tooltip: 'Attach the selected text to your message',
              onPressed: pane.selectedText == null ? null : () => widget.onAttachText!('terminal selection.txt', pane.selectedText!),
            ),
          ),
          ToolButton(
            key: const ValueKey('terminal attach output'),
            icon: Icons.attach_file,
            tooltip: 'Attach the last output to your message',
            onPressed: () {
              final text = pane.lastOutput();
              if (text != null) widget.onAttachText!('terminal output.txt', text);
            },
          ),
        ],
      ],
    )));
  }

  Widget _elsewhere(BuildContext context) => Center(
    child: Padding(
      padding: const EdgeInsets.all(16),
      child: Column(mainAxisSize: MainAxisSize.min, children: [
        Text(context.t('window.terminal_here'), key: const ValueKey('terminal in window'), textAlign: TextAlign.center),
        if (widget.onBringBack != null) ...[
          const SizedBox(height: 12),
          FilledButton(key: const ValueKey('terminal bring back'), onPressed: widget.onBringBack, child: Text(context.t('window.terminal_back'))),
        ],
      ]),
    ),
  );

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: workspace,
    builder: (context, _) {
      final active = workspace.active;
      if (workspace.inWindow && !widget.window) return _elsewhere(context);
      if (workspace.takeFocusWish()) _takeKeyboard();
      return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        if (widget.showToolbar) ...[_toolbar(context), const Divider(height: 1)],
        Expanded(
          child: active == null
              ? Center(child: FilledButton.icon(key: const ValueKey('terminal start'), onPressed: workspace.newTab, icon: const Icon(Icons.add), label: const Text('New shell')))
              : Stack(fit: StackFit.expand, children: [
                  // Every tab stays built, so its screen and scroll position are where they were left.
                  for (final tab in workspace.tabs)
                    KeptAlive(
                      key: ValueKey('terminal screen ${tab.id}'),
                      shown: identical(tab, active),
                      child: Row(children: [
                        for (final (index, pane) in tab.panes.indexed) ...[
                          if (index > 0) VerticalDivider(width: 1, color: Theme.of(context).dividerColor),
                          Expanded(child: _Screen(key: ObjectKey(pane), pane: pane, onFocus: () => workspace.focus(tab, pane), onClose: () => workspace.closePane(tab, pane))),
                        ],
                      ]),
                    ),
                ]),
        ),
      ]);
    },
  );
}

/// Says [text] where the person looks, when there is somewhere to say it.
void _tell(BuildContext context, String text) => ShellNotices.maybeOf(context)?.show(text, kind: NoticeKind.error);

/// Copies what is selected in [pane]; says why when the platform refused.
Future<void> copyFromTerminal(BuildContext context, TerminalPane pane) async {
  try {
    await pane.copy();
  } on ClipboardRefused catch (refused) {
    if (context.mounted) _tell(context, refused.message);
  }
}

/// Pastes the clipboard into [pane] as the menu's Paste does; says why when the platform refused or the clipboard holds no text.
Future<void> pasteIntoTerminal(BuildContext context, TerminalPane pane) async {
  final problem = await pane.pasteClipboard();
  if (problem != null && context.mounted) _tell(context, problem);
}

class _Screen extends StatefulWidget {
  const _Screen({super.key, required this.pane, required this.onFocus, required this.onClose});

  final TerminalPane pane;
  final VoidCallback onFocus;
  final VoidCallback onClose;

  @override
  State<_Screen> createState() => _ScreenState();
}

class _ScreenState extends State<_Screen> {
  static const _theme = TerminalThemes.defaultTheme;

  TerminalPane get pane => widget.pane;
  VoidCallback? _stopListening;
  Object? _listeningIn;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    // A paste the platform delivers itself (a browser's paste event) goes to the shell that has the keyboard, and only to it. It comes
    // to the window the view is in, so the listening follows the view: a terminal moved to another window listens there instead.
    final document = viewDocument(context);
    pane.viewContext = context;
    if (_stopListening != null && identical(_listeningIn, document)) return;
    _stopListening?.call();
    _listeningIn = document;
    _stopListening = pane.clipboard.onPaste(document: document, (text) {
      if (!pane.focusNode.hasPrimaryFocus) return false;
      pane.paste(text);
      pane.view.clearSelection();
      return true;
    });
  }

  @override
  void dispose() {
    _stopListening?.call();
    if (pane.viewContext == context) pane.viewContext = null;
    super.dispose();
  }

  Future<void> _menu(BuildContext context, Offset at) async {
    final overlay = Overlay.of(context).context.findRenderObject()! as RenderBox;
    final choice = await showMenu<String>(
      context: context,
      position: RelativeRect.fromRect(at & Size.zero, Offset.zero & overlay.size),
      items: [
        PopupMenuItem(key: const ValueKey('terminal context copy'), value: 'copy', enabled: pane.selection != null, child: const Text('Copy')),
        const PopupMenuItem(key: ValueKey('terminal context paste'), value: 'paste', child: Text('Paste')),
        const PopupMenuItem(key: ValueKey('terminal context select all'), value: 'all', child: Text('Select all')),
      ],
    );
    if (!context.mounted) return;
    switch (choice) {
      case 'copy':
        await copyFromTerminal(context, pane);
      case 'paste':
        await pasteIntoTerminal(context, pane);
      case 'all':
        pane.selectAll();
    }
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: pane,
    builder: (context, _) {
      final look = context.chatLook;
      final note = switch (pane.state) {
        PaneState.starting => 'Starting the shell…',
        PaneState.running => null,
        PaneState.exited => 'The shell ended (exit status ${pane.exitCode}).',
        PaneState.failed => pane.problem ?? 'The shell could not be started.',
      };
      return ColoredBox(
        color: _theme.background,
        child: Column(children: [
          Expanded(
            child: Listener(
              onPointerDown: (_) => widget.onFocus(),
              // The screen's selection area stays out of the terminal: the terminal selects its own cells and copies with its own keys.
              child: SelectionContainer.disabled(
                child: TerminalView(
                  pane.terminal,
                  key: ValueKey('terminal view ${pane.hashCode}'),
                  controller: pane.view,
                  focusNode: pane.focusNode,
                  padding: const EdgeInsets.all(6),
                  theme: _theme,
                  textStyle: terminalTextStyle,
                  // The clipboard keys are `terminalClipboardKey`'s; the terminal's own shortcuts, which use the system clipboard
                  // directly and take Ctrl+A from the shell, are left out.
                  shortcuts: const {},
                  onKeyEvent: (_, event) => terminalClipboardKey(event, pane, say: (problem) {
                    if (mounted) _tell(this.context, problem);
                  }),
                  onSecondaryTapDown: (details, _) => unawaited(_menu(context, details.globalPosition)),
                ),
              ),
            ),
          ),
          TerminalStrip(pane: pane),
          if (note != null)
            Container(
              key: const ValueKey('terminal note'),
              color: const Color(0xFF2A2A2A),
              padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 4),
              child: Row(children: [
                Expanded(child: Text(note, style: TextStyle(fontSize: 12, color: pane.state == PaneState.failed ? look.danger : const Color(0xFFCCCCCC)))),
                if (pane.state == PaneState.exited || pane.state == PaneState.failed) ...[
                  TextButton(key: const ValueKey('terminal restart'), onPressed: pane.start, child: const Text('Start again')),
                  TextButton(key: const ValueKey('terminal close shell'), onPressed: widget.onClose, child: const Text('Close')),
                ],
              ]),
            ),
        ]),
      );
    },
  );
}

