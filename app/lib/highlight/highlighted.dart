import 'package:caney/code.dart' show CodeKind, CodeLanguage, CodeSpan, LexState, MarkdownCode, codeColours, languageForPath, lexLine, sniffLanguage;
import 'package:coqui_acp_chat/coqui_acp_chat.dart' show ToolCall, ToolText;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart';
import 'package:material_ui/material_ui.dart';

/// The longest block drawn in one go (a chat message's code block, a tool's output): past it the block is plain, since it is lexed
/// when it is built. A file preview has no such limit: it lexes the lines in view.
const int eagerLimit = 128 * 1024;

/// A text read line by line is drawn plain past this: past what the Files preview reads.
const int maxColouredChars = 2 * 1024 * 1024;

/// What each kind of code is drawn as over [base] in the conversation's colours [look]. caney colours a whole block of Markdown;
/// this is for the lines drawn one at a time.
Map<CodeKind, TextStyle> codeStyles(ChatLook look, TextStyle base) => {
  CodeKind.plain: base,
  CodeKind.keyword: base.copyWith(color: look.accent),
  CodeKind.type: base.copyWith(color: look.text, fontWeight: FontWeight.w600),
  CodeKind.literal: base.copyWith(color: look.warning),
  CodeKind.string: base.copyWith(color: look.success),
  CodeKind.number: base.copyWith(color: look.warning),
  CodeKind.comment: base.copyWith(color: look.muted, fontStyle: FontStyle.italic),
  CodeKind.meta: base.copyWith(color: Color.lerp(look.muted, look.accent, 0.5)),
  CodeKind.inserted: base.copyWith(color: look.success),
  CodeKind.deleted: base.copyWith(color: look.danger),
};

/// How many lines apart the lexer's carried state is kept, so reaching a line far down lexes at most this many before it.
const int _stride = 64;

/// The lines of one text, lexed as they are asked for: line [at] is lexed from the nearest checkpoint before it, and the state at
/// each checkpoint is kept, so scrolling through a long file does the work of the lines drawn, once.
final class HighlightedLines {
  HighlightedLines(this.lines, this.language, {int maxChars = maxColouredChars})
    : _on = language != null && lines.fold<int>(0, (sum, line) => sum + line.length) <= maxChars;

  final List<String> lines;
  final CodeLanguage? language;
  final bool _on;

  /// The state before line `k * _stride`, for the checkpoints reached so far.
  final List<LexState> _checkpoints = [0];

  /// Whether this text is coloured at all.
  bool get highlighted => _on;

  /// How many lines were lexed so far: what a test reads to see that scrolling did not lex the whole file.
  int lexed = 0;

  /// The spans of line [at].
  List<CodeSpan> spansAt(int at) {
    final language = this.language;
    if (!_on || language == null || at < 0 || at >= lines.length) return const [];
    var k = at ~/ _stride;
    // Reach the checkpoint of line `at`'s block, lexing on from the last one known.
    while (_checkpoints.length <= k) {
      final from = (_checkpoints.length - 1) * _stride;
      var state = _checkpoints.last;
      for (var i = from; i < from + _stride; i++) {
        state = lexLine(language, lines[i], state).$2;
        lexed++;
      }
      _checkpoints.add(state);
    }
    var state = _checkpoints[k];
    for (var i = k * _stride; i < at; i++) {
      state = lexLine(language, lines[i], state).$2;
      lexed++;
    }
    lexed++;
    return lexLine(language, lines[at], state).$1;
  }
}

/// [line] as a text span, each of its [spans] in the style of its kind.
TextSpan lineSpan(String line, List<CodeSpan> spans, Map<CodeKind, TextStyle> styles) {
  if (spans.isEmpty) return TextSpan(text: line, style: styles[CodeKind.plain]);
  final children = <TextSpan>[];
  var at = 0;
  for (final span in spans) {
    if (span.start > at) children.add(TextSpan(text: line.substring(at, span.start)));
    children.add(TextSpan(text: line.substring(span.start, span.end), style: styles[span.kind]));
    at = span.end;
  }
  if (at < line.length) children.add(TextSpan(text: line.substring(at)));
  return TextSpan(style: styles[CodeKind.plain], children: children);
}

/// The package's code-line hook for [look]: a line of a changed file, a permission's diff or a tool's patch is coloured as the
/// language of [path] says, and left plain with no path, an unknown language or a line past [eagerLimit].
CodeSpans codeSpansFor(ChatLook look) => (line, path, style) {
  final language = languageForPath(path);
  if (language == null || line.length > eagerLimit) return TextSpan(text: line, style: style);
  return lineSpan(line, lexLine(language, line).$1, codeStyles(look, style));
};

final Map<String, List<List<CodeSpan>>> _recent = {};

/// The spans of every line of [code] in [language], kept for the last few blocks so a rebuild does not lex them again.
List<List<CodeSpan>> _lexAll(CodeLanguage language, List<String> lines, String code) {
  final key = '${language.id}\u0000$code';
  final kept = _recent.remove(key);
  if (kept != null) {
    _recent[key] = kept;
    return kept;
  }
  var state = 0;
  final all = <List<CodeSpan>>[];
  for (final line in lines) {
    final (spans, next) = lexLine(language, line, state);
    all.add(spans);
    state = next;
  }
  _recent[key] = all;
  if (_recent.length > 48) _recent.remove(_recent.keys.first);
  return all;
}

/// [code] as one text span coloured as [language], or plain when it is too long to lex in one go or [language] is null.
TextSpan codeSpan(BuildContext context, String code, CodeLanguage? language, TextStyle base) {
  final styles = codeStyles(context.chatLook, base);
  if (language == null || code.length > eagerLimit) return TextSpan(text: code, style: base);
  final lines = code.split('\n');
  final all = _lexAll(language, lines, code);
  return TextSpan(style: base, children: [
    for (var i = 0; i < lines.length; i++) ...[
      if (i > 0) const TextSpan(text: '\n'),
      lineSpan(lines[i], all[i], styles),
    ],
  ]);
}

/// A tool's output as a box of at most 320 px that scrolls, coloured as [language].
class CodeOutput extends StatelessWidget {
  const CodeOutput({super.key, required this.text, required this.language});

  final String text;
  final CodeLanguage? language;

  @override
  Widget build(BuildContext context) {
    final look = context.chatLook;
    final base = TextStyle(fontFamily: look.codeFont, fontSize: 12, height: 1.35, color: look.text);
    return Container(
      constraints: const BoxConstraints(maxHeight: 320),
      width: double.infinity,
      padding: const EdgeInsets.all(8),
      decoration: BoxDecoration(color: look.code, borderRadius: BorderRadius.circular(look.radius / 2)),
      child: SingleChildScrollView(child: Text.rich(codeSpan(context, text, language, base))),
    );
  }
}

/// The code-block colouring every [AgentMarkdown] of the app is given; one function for every build so a growing reply keeps its
/// earlier blocks.
final MarkdownCode markdownCode = codeColours();

/// The path of a tool call's location, without a line number.
String? _locationPath(String place) {
  final cut = RegExp(r':\d+(:\d+)?$').firstMatch(place);
  return cut == null ? place : place.substring(0, cut.start);
}

/// Colours a text a tool call read from a file, its language by the file's name, else as it looks. A piece nothing is known of is
/// left to the next renderer, as are an edit and a patch, which the package draws as differences.
final ChatRenderers highlightRenderers = ChatRenderers(
  block: [
    (context, ToolCall tool, block) {
      switch (block) {
        case ToolText(:final text):
          CodeLanguage? language;
          for (final place in tool.locations) {
            language = languageForPath(_locationPath(place));
            if (language != null) break;
          }
          language ??= sniffLanguage(text);
          return language == null ? null : CodeOutput(text: text, language: language);
        default:
          return null;
      }
    },
  ],
);
