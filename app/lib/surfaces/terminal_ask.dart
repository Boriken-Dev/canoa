/// What a terminal asks the person before it acts on text that did not come from their own keys: a program's request to put text on
/// the clipboard, and an agent's command that would run more than one line.
library;

/// The most characters a program's copy request is offered with; a longer text is not offered at all.
const terminalCopyLimit = 1 << 20;

/// The longest preview line the strip shows before it cuts it.
const _previewWidth = 100;

enum TerminalAskKind {
  /// A program asked to put [TerminalAsk.text] on the clipboard.
  copy,

  /// A command of several lines that this shell would run as they arrive.
  command,

  /// A command was typed with control characters taken out; nothing is waiting for an answer.
  cleaned,
}

/// One question on a pane's strip. The pane holds the last one only.
final class TerminalAsk {
  const TerminalAsk._(this.kind, {this.text = '', this.lines = 1, this.cleaned = false, this.problem});

  const TerminalAsk.copy(String text) : this._(TerminalAskKind.copy, text: text);

  TerminalAsk.command(PreparedCommand command) : this._(TerminalAskKind.command, text: command.text, lines: command.lines, cleaned: command.cleaned);

  const TerminalAsk.cleaned() : this._(TerminalAskKind.cleaned, cleaned: true);

  final TerminalAskKind kind;

  /// The text asked about, as it came (a command's line breaks are `\n`).
  final String text;

  /// How many lines a command has.
  final int lines;

  /// Whether control characters were taken out of the command.
  final bool cleaned;

  /// Why the last answer did not work, in words; null before one was tried.
  final String? problem;

  /// How many characters a copy request holds.
  int get characters => text.runes.length;

  /// Whether the text is too long to be offered.
  bool get tooLarge => kind == TerminalAskKind.copy && text.length > terminalCopyLimit;

  /// The same question after an answer that did not work.
  TerminalAsk failed(String why) => TerminalAsk._(kind, text: text, lines: lines, cleaned: cleaned, problem: why);

  /// What the strip shows of the text: the first line of a copy, with its control characters made visible; a command's lines.
  List<String> get preview {
    if (kind == TerminalAskKind.cleaned || tooLarge) return const [];
    if (kind == TerminalAskKind.copy) return [visible(firstLine(text))];
    return [for (final line in text.split('\n')) visible(line)];
  }
}

/// A command ready to be typed: its trailing line breaks dropped, its control characters taken out, its lines counted.
final class PreparedCommand {
  const PreparedCommand(this.text, this.lines, this.cleaned);

  /// The command with `\n` between lines.
  final String text;
  final int lines;

  /// Whether control characters were taken out.
  final bool cleaned;

  bool get isEmpty => text.isEmpty;
}

final _controls = RegExp(r'[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f-\u009f]');

/// [raw] as a command to type: line breaks of any kind are `\n`, those at its end are dropped, and every control character other
/// than a line break and a tab is taken out.
PreparedCommand prepareCommand(String raw) {
  final lines = raw.replaceAll('\r\n', '\n').replaceAll('\r', '\n');
  final clean = lines.replaceAll(_controls, '');
  var end = clean.length;
  while (end > 0 && clean[end - 1] == '\n') {
    end--;
  }
  final text = clean.substring(0, end);
  return PreparedCommand(text, text.isEmpty ? 0 : '\n'.allMatches(text).length + 1, clean.length != lines.length);
}

/// The first line of [text].
String firstLine(String text) {
  final end = text.indexOf(RegExp(r'[\r\n]'));
  return end < 0 ? text : text.substring(0, end);
}

/// [text] with each control character drawn as its picture (`␛` for escape), and a long line cut.
String visible(String text) {
  final out = StringBuffer();
  var count = 0;
  for (final rune in text.runes) {
    if (count == _previewWidth) {
      out.write('…');
      break;
    }
    if (rune < 0x20 && rune != 0x09) {
      out.writeCharCode(0x2400 + rune);
    } else if (rune == 0x7f) {
      out.writeCharCode(0x2421);
    } else if (rune >= 0x80 && rune <= 0x9f) {
      out.write('\u2426');
    } else if (rune == 0x09) {
      out.write('\u2192');
    } else {
      out.writeCharCode(rune);
    }
    count++;
  }
  return out.toString();
}
