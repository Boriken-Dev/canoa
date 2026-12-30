import 'dart:async';

import 'package:caney/shell.dart' show ShellWords, openAddressText;
import 'package:caney/text.dart' show showHidden;
import 'package:coqui_acp_chat/coqui_acp_chat.dart' show MessageRole;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart';
import 'package:material_ui/material_ui.dart';

final RegExp _webAddress = RegExp(r'^\s*(?:https?:|//)', caseSensitive: false);

/// What stands in a Markdown text for a picture at a web address: its words and its whole address, which a press opens as a link
/// does. Nothing is fetched: the address may carry words of the conversation, put there by something the agent read. Null for any
/// other picture, which then shows its words. A top-level function, so a text that grows keeps the blocks it has.
Widget? webPicture(BuildContext context, String address, String alt) =>
    _webAddress.hasMatch(address) ? WebPicture(address: address, alt: alt) : null;

/// A picture at [address] that is not fetched.
class WebPicture extends StatelessWidget {
  const WebPicture({super.key, required this.address, this.alt = ''});

  final String address;
  final String alt;

  @override
  Widget build(BuildContext context) {
    final look = context.chatLook;
    final word = ShellWords.of(context).markdownPicture;
    return Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
      Text(alt.isEmpty ? word : '$word: $alt', style: TextStyle(color: look.muted)),
      Semantics(
        link: true,
        child: InkWell(
          onTap: () => unawaited(openAddressText(context, address)),
          child: Text(showHidden(address), style: TextStyle(color: look.accent, decoration: TextDecoration.underline, decorationColor: look.accent)),
        ),
      ),
    ]);
  }
}

Widget? _drawAgent(BuildContext context, ChatEntryData entry) {
  if (entry.role != MessageRole.agent) return null;
  final look = context.chatLook;
  return MessageBox(color: look.agent, inBubble: look.agentInBubble, copy: entry.text, child: AgentMarkdown(text: entry.text, picture: webPicture));
}

final ChatRenderers _agentMessages = ChatRenderers(entry: [_drawAgent]);
final Expando<ChatRenderers> _withPictures = Expando();

/// [renderers] over the drawing of an agent's message the chat widgets would do themselves, with [webPicture]. What a transcript
/// is given; the same object for the same [renderers].
ChatRenderers withWebPictures(ChatRenderers renderers) => _withPictures[renderers] ??= _agentMessages.merge(renderers);
