import 'dart:async';

import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../l10n/app_text.dart';
import 'terminal_controller.dart';

/// What a shell asks the person: a program's request to copy text, an agent's command of several lines, and the note that a command
/// was cleaned. It sits under the screen, so the prompt stays in view, and never takes the keyboard: the shell keeps it until the
/// person asks for the strip (F6, or a click), and gets it back with the answer. A screen reader hears it once, when
/// it appears.
class TerminalStrip extends StatelessWidget {
  const TerminalStrip({super.key, required this.pane});

  final TerminalPane pane;

  /// Whatever the answer, the keyboard goes back to the shell.
  void _answer(VoidCallback answer) {
    answer();
    pane.focusNode.requestFocus();
  }

  @override
  Widget build(BuildContext context) {
    final ask = pane.ask;
    if (ask == null) return const SizedBox.shrink();
    final look = context.chatLook;
    final message = switch (ask.kind) {
      TerminalAskKind.copy when ask.tooLarge => context.t('terminal.copy_too_large', {'count': ask.characters}),
      TerminalAskKind.copy => context.t(ask.characters == 1 ? 'terminal.copy_ask_one' : 'terminal.copy_ask', {'count': ask.characters}),
      TerminalAskKind.command => context.t('terminal.command_ask', {'count': ask.lines}),
      TerminalAskKind.cleaned => context.t('terminal.cleaned'),
    };
    final lines = ask.preview;
    final note = ask.kind == TerminalAskKind.command && ask.cleaned ? context.t('terminal.cleaned') : null;
    final spoken = [message, ...lines.take(6), ?note, ?ask.problem, context.t('terminal.ask_hint')].join('. ');

    final actions = <(String, String, VoidCallback)>[
      if (ask.kind == TerminalAskKind.cleaned || ask.tooLarge) ('ok', context.t('terminal.ok'), pane.dismissAsk),
      if (ask.kind == TerminalAskKind.command) ('type', context.t('terminal.type_it'), pane.answerType),
      if (ask.kind != TerminalAskKind.cleaned && !ask.tooLarge) ('copy', context.t('terminal.copy'), () => unawaited(pane.answerCopy())),
      if (ask.kind != TerminalAskKind.cleaned && !ask.tooLarge) ('dont', context.t('terminal.dont'), pane.dismissAsk),
      if (ask.kind == TerminalAskKind.copy && !ask.tooLarge) ('always', context.t('terminal.always'), () => unawaited(pane.answerAlways())),
    ];

    final mono = TextStyle(fontFamily: 'Source Code Pro', fontFamilyFallback: const ['Consolas', 'Menlo', 'monospace'], fontSize: 12, color: look.text);
    return FocusScope(
      child: CallbackShortcuts(
        bindings: {const SingleActivator(LogicalKeyboardKey.escape): () => _answer(pane.dismissAsk)},
        child: Semantics(
          container: true,
          liveRegion: true,
          label: spoken,
          child: Material(
            key: const ValueKey('terminal ask'),
            color: look.raised,
            child: DecoratedBox(
              decoration: BoxDecoration(border: Border(top: BorderSide(color: look.border))),
              child: Padding(
                padding: const EdgeInsets.fromLTRB(10, 6, 10, 4),
                child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
                  ExcludeSemantics(
                    child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
                      Text(message, key: const ValueKey('terminal ask message'), style: TextStyle(fontSize: 12.5, fontWeight: FontWeight.w600, color: look.text)),
                      if (lines.isNotEmpty)
                        Padding(
                          padding: const EdgeInsets.only(top: 3),
                          child: ConstrainedBox(
                            constraints: const BoxConstraints(maxHeight: 96),
                            child: SingleChildScrollView(
                              child: Text(lines.join('\n'), key: const ValueKey('terminal ask preview'), style: mono, maxLines: ask.kind == TerminalAskKind.copy ? 2 : null, overflow: TextOverflow.ellipsis),
                            ),
                          ),
                        ),
                      if (note != null) Text(note, key: const ValueKey('terminal ask cleaned'), style: TextStyle(fontSize: 12, color: look.muted)),
                      if (ask.problem != null) Text(ask.problem!, key: const ValueKey('terminal ask problem'), style: TextStyle(fontSize: 12, color: look.danger)),
                    ]),
                  ),
                  Wrap(spacing: 4, runSpacing: 0, children: [
                    for (final (index, (name, label, run)) in actions.indexed)
                      TextButton(
                        key: ValueKey('terminal ask $name'),
                        focusNode: index == 0 ? pane.askFocus : null,
                        style: TextButton.styleFrom(visualDensity: VisualDensity.compact, textStyle: const TextStyle(fontSize: 12.5)),
                        onPressed: () => _answer(run),
                        child: Text(label),
                      ),
                  ]),
                ]),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
