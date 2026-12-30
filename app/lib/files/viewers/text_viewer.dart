import 'package:caney/code.dart' show CodeLanguage, languageForPath, lexLine, sniffLanguage;
import 'package:caney/text.dart' show showHidden;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' show ChatLookOf;
import 'package:material_ui/material_ui.dart';

import '../../highlight/highlighted.dart';
import '../../theme/look.dart';
import 'file_viewer.dart';
import 'file_sample.dart';

/// The lines of [text] as shown: each cut into pieces of at most [lineLength] characters, so no one line is a layout of the whole
/// file, with a carriage return before a line break dropped.
List<String> previewLines(String text) {
  final lines = <String>[];
  for (final line in text.split('\n')) {
    final bare = line.endsWith('\r') ? line.substring(0, line.length - 1) : line;
    if (bare.length <= lineLength) {
      lines.add(bare);
      continue;
    }
    var at = 0;
    while (at < bare.length) {
      var end = at + lineLength > bare.length ? bare.length : at + lineLength;
      // Not between the halves of one character.
      if (end < bare.length && bare.codeUnitAt(end) >= 0xdc00 && bare.codeUnitAt(end) <= 0xdfff) {
        end--;
      }
      lines.add(bare.substring(at, end));
      at = end;
    }
  }
  return lines;
}

/// The longest piece of a line the preview lays out at once.
const int lineLength = 400;

/// The language of [sample]: by its file name, else by what it starts with; null for plain text.
CodeLanguage? languageOfSample(FileSample sample) =>
    sample.memo('language', () => languageForPath(sample.path) ?? (sample.isText ? sniffLanguage(sample.text ?? '') : null));

/// [text] as read-only monospace lines, laid out as they scroll into view and, for a [language], coloured as they do: only the
/// lines drawn are lexed.
class TextLines extends StatefulWidget {
  const TextLines({super.key, required this.text, this.language});

  final String text;
  final CodeLanguage? language;

  @override
  State<TextLines> createState() => _TextLinesState();
}

class _TextLinesState extends State<TextLines> {
  late List<String> _lines = previewLines(widget.text);
  HighlightedLines? _lexed;

  @override
  void didUpdateWidget(TextLines old) {
    super.didUpdateWidget(old);
    if (old.text != widget.text) _lines = previewLines(widget.text);
    if (old.text != widget.text || old.language != widget.language) _lexed = null;
  }

  @override
  Widget build(BuildContext context) {
    final look = context.chatLook;
    final lexed = _lexed ??= HighlightedLines(_lines, widget.language);
    final base = TextStyle(fontFamily: monospaceFont, fontSize: 12, color: lexed.highlighted ? look.text : null);
    final styles = codeStyles(look, base);
    return ListView.builder(
      key: const ValueKey('files text'),
      padding: const EdgeInsets.all(16),
      itemCount: _lines.length,
      itemBuilder: (context, at) {
        final line = _lines[at];
        if (!lexed.highlighted) return SelectableText(showHidden(line), key: ValueKey('files line $at'), style: base);
        // A line is lexed as written; what is shown has the hidden characters spelt out, so its spans are cut from that text.
        final shown = showHidden(line);
        final spans = shown == line ? lexed.spansAt(at) : lexLine(widget.language!, shown, 0).$1;
        return SelectableText.rich(lineSpan(shown, spans, styles), key: ValueKey('files line $at'));
      },
    );
  }
}

/// Any text, as it is written: the viewer a file with no better one is shown by.
class TextViewer extends FileViewer {
  const TextViewer();

  static const String viewerId = 'text';

  @override
  String get id => viewerId;
  @override
  String get labelKey => 'files.viewer.text';
  @override
  int get priority => -10;

  @override
  bool canShow(FileSample sample) => sample.isText;

  @override
  bool matches(FileSample sample, String type) => canShow(sample);

  @override
  Widget build(BuildContext context, FileViewRequest request) =>
      TextLines(text: request.sample.text ?? '', language: languageOfSample(request.sample));
}
