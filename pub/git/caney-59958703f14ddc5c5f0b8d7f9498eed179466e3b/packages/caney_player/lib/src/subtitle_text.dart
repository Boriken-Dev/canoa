import 'package:flutter/foundation.dart';

/// One cue of a subtitle file, as plain lines.
@immutable
final class Cue {
  const Cue(this.from, this.to, this.lines);

  final Duration from, to;
  final List<String> lines;
}

final _timing = RegExp(
  r'^\s*((?:\d+:)?\d{1,2}:\d{2}(?:[.,]\d{1,3})?)\s*-->\s*((?:\d+:)?\d{1,2}:\d{2}(?:[.,]\d{1,3})?)',
);

/// A cue's number in SubRip.
final _number = RegExp(r'^\s*\d+\s*$');

Duration _time(String text) {
  final parts = text.replaceAll(',', '.').split(':');
  var seconds = 0.0;
  for (final part in parts) {
    seconds = seconds * 60 + double.parse(part);
  }
  return Duration(milliseconds: (seconds * 1000).round());
}

/// `<i>`, `</c>`, `<v Ana>` and `<00:01.500>`; a `<` that no name follows is text.
final _voiceAndTags = RegExp(
  r'</?[a-zA-Z][^<>]*>|<(?:\d+:)?\d{2}:\d{2}[.,]\d{3}>',
);

/// ASS override blocks, which SubRip files often carry.
final _overrides = RegExp(r'\{\\[^}]*\}');

/// A new line, as written or as ASS writes it.
final _break = RegExp(r'\n|\\N');

/// A character written by its name or its number.
final _entity = RegExp(
  r'&(#[0-9]+|#[xX][0-9a-fA-F]+|amp|lt|gt|quot|apos|nbsp|lrm|rlm);',
);

const _named = {
  'amp': '&',
  'lt': '<',
  'gt': '>',
  'quot': '"',
  'apos': "'",
  'nbsp': ' ',
  'lrm': '\u200e',
  'rlm': '\u200f',
};

String _character(Match written) {
  final name = written[1]!;
  final named = _named[name];
  if (named != null) return named;
  final code = name[1] == 'x' || name[1] == 'X'
      ? int.tryParse(name.substring(2), radix: 16)
      : int.tryParse(name.substring(1));
  return code == null || code > 0x10ffff
      ? written[0]!
      : String.fromCharCode(code);
}

/// A cue's text without marks, places or colours, a line an entry.
List<String> plainLines(String text) => [
  for (final line in text.split(_break))
    if (_plain(line) case final plain when plain.isNotEmpty) plain,
];

String _plain(String line) => line
    .replaceAll(_voiceAndTags, '')
    .replaceAll(_overrides, '')
    .replaceAllMapped(_entity, _character)
    .trim();

/// The cues of a SubRip or WebVTT file, in the order they begin. What is not a cue (a header, a note, a style) is passed over.
List<Cue> parseCues(String file) {
  final cues = <Cue>[];
  final text = file
      .replaceFirst('\ufeff', '')
      .replaceAll('\r\n', '\n')
      .replaceAll('\r', '\n');
  final lines = text.split('\n');
  for (var i = 0; i < lines.length; i++) {
    final match = _timing.firstMatch(lines[i]);
    if (match == null) continue;
    var next = i + 1;
    while (next < lines.length &&
        lines[next].trim().isNotEmpty &&
        !_timing.hasMatch(lines[next])) {
      next++;
    }
    var end = next;
    // With no blank line before the next cue, its number is not this one's text.
    if (next < lines.length &&
        _timing.hasMatch(lines[next]) &&
        end > i + 1 &&
        _number.hasMatch(lines[end - 1])) {
      end--;
    }
    final shown = plainLines(lines.sublist(i + 1, end).join('\n'));
    if (shown.isNotEmpty) {
      cues.add(Cue(_time(match[1]!), _time(match[2]!), shown));
    }
    i = next - 1;
  }
  // Those that begin together keep the order of the file.
  mergeSort(cues, compare: (a, b) => a.from.compareTo(b.from));
  return cues;
}

/// The lines of every cue that covers [at].
List<String> linesAt(List<Cue> cues, Duration at) => [
  for (final cue in cues)
    if (cue.from <= at && at < cue.to) ...cue.lines,
];
