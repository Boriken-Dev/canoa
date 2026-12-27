/// The person's answer in the conversation: the turn the host made of it, drawn as what was said about each ask, with a way to the
/// ask itself.
library;

import 'package:canoa_client/asks/ask.dart';
import 'package:canoa_client/chat/agent_events.dart' show MessageRole;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' as chat;
import 'package:material_ui/material_ui.dart';

import '../l10n/app_text.dart';
import '../listenable.dart';
import 'asks_feature.dart';

/// The turns of the host's that carried answers, by their text, as the conversations' updates marked them.
final class AskTurns {
  final _refs = <String, List<String>>{};

  /// Keeps what [update] carries, when it is such a turn.
  void heard(Map<String, Object?> update) {
    if (askTurnOf(update) case (final text, final refs)) _refs[text.trim()] = refs;
  }

  /// Keeps a turn the host names beside a history it recorded, whose lines carry no mark.
  void recorded(Object? turn) {
    if (askTurnNamed(turn) case (final text, final refs)) _refs[text.trim()] = refs;
  }

  List<String>? refsOf(String text) => _refs.isEmpty ? null : _refs[text.trim()];
}

/// Draws the person's turns that carried answers.
chat.ChatRenderers askTurnRenderers(AsksFeature feature, AskTurns turns) => chat.ChatRenderers(
  entry: [
    (context, entry) {
      if (entry.role != MessageRole.user) return null;
      final refs = turns.refsOf(entry.text);
      return refs == null ? null : AskTurnCard(feature: feature, refs: refs, text: entry.text);
    },
  ],
);

class AskTurnCard extends StatefulWidget {
  const AskTurnCard({super.key, required this.feature, required this.refs, required this.text});

  final AsksFeature feature;
  final List<String> refs;

  /// The turn as the agent was given it.
  final String text;

  @override
  State<AskTurnCard> createState() => _AskTurnCardState();
}

class _AskTurnCardState extends State<AskTurnCard> {
  bool _whole = false;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.feature.model.listenable,
    builder: (context, _) {
      final look = context.chatLook;
      final blocks = askTurnBlocks(widget.text, widget.refs);
      final named = blocks.values.every((block) => block != null);
      return chat.MessageBox(
        color: look.user,
        inBubble: true,
        child: Column(key: const Key('ask-turn'), mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
          Row(mainAxisSize: MainAxisSize.min, children: [
            Icon(Icons.inbox_outlined, size: 16, color: look.muted),
            const SizedBox(width: 6),
            Flexible(child: Text(context.t('asks.turn.title'), style: TextStyle(color: look.muted, fontSize: 12, fontWeight: FontWeight.w600))),
          ]),
          for (final ref in widget.refs) _answer(context, ref, blocks[ref]),
          if (!named || _whole)
            Padding(padding: const EdgeInsets.only(top: 6), child: SelectableText(widget.text, style: TextStyle(fontSize: look.bodySize))),
          if (named)
            TextButton(
              key: const Key('ask-turn-whole'),
              onPressed: () => setState(() => _whole = !_whole),
              child: Text(context.t(_whole ? 'asks.turn.hide' : 'asks.turn.show')),
            ),
        ]),
      );
    },
  );

  Widget _answer(BuildContext context, String ref, String? block) {
    final look = context.chatLook;
    final ask = widget.feature.model[ref];
    // The first line names the ask and may say what was done to it; the lines under it are what was picked and written.
    final lines = block?.split('\n') ?? const <String>[];
    final named = ask == null ? null : '$ref "${ask.title}"';
    final head = lines.isEmpty || named == null || !lines.first.startsWith(named) ? '' : lines.first.substring(named.length);
    final said = [
      if (head.replaceFirst(':', '').trim() case final word when word.isNotEmpty) word,
      for (final line in lines.skip(1)) line.startsWith('  ') ? line.substring(2) : line,
    ].join('\n');
    return Padding(
      padding: const EdgeInsets.only(top: 6),
      child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
        if (ask == null)
          Text(lines.isEmpty ? ref : lines.first, style: const TextStyle(fontWeight: FontWeight.w600))
        else
          Semantics(
            link: true,
            child: InkWell(
              key: Key('ask-turn-link-$ref'),
              onTap: () => widget.feature.reveal(ref),
              child: Tooltip(
                message: context.t('asks.turn.open', {'title': ask.title}),
                child: Text(ask.title, style: TextStyle(color: look.accent, fontWeight: FontWeight.w600, decoration: TextDecoration.underline)),
              ),
            ),
          ),
        if (said.isNotEmpty) SelectableText(said, style: TextStyle(fontSize: look.bodySize)),
      ]),
    );
  }
}
