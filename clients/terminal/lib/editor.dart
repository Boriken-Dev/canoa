import 'dart:io';

String? configuredEditor() {
  for (final name in ['VISUAL', 'EDITOR']) {
    final value = Platform.environment[name];
    if (value != null && value.trim().isNotEmpty) return value;
  }
  return null;
}

/// Shell words with quotes and escapes, without expansion or shell execution.
List<String> editorCommand(String source) {
  final words = <String>[];
  final word = StringBuffer();
  String? quote;
  var started = false;
  for (var i = 0; i < source.length; i++) {
    final char = source[i];
    if (char == quote) {
      quote = null;
    } else if (quote == null && (char == "'" || char == '"')) {
      quote = char;
      started = true;
    } else if (quote == null && char.trim().isEmpty) {
      if (started) words.add(word.toString());
      word.clear();
      started = false;
    } else {
      if (char == '\\' && quote != "'") {
        if (i + 1 == source.length && quote == null) {
          throw FormatException('Unfinished escape');
        }
        if (i + 1 < source.length) {
          final next = source[i + 1];
          if (quote == null ||
              next == '"' ||
              next == '\\' ||
              next == r'$' ||
              next.codeUnitAt(0) == 96) {
            word.write(next);
            i++;
            started = true;
            continue;
          }
        }
      }
      word.write(char);
      started = true;
    }
  }
  if (quote != null) throw FormatException('Unclosed quote');
  if (started) words.add(word.toString());
  if (words.isEmpty || words.first.isEmpty) {
    throw FormatException('No editor command');
  }
  return words;
}

Future<void> startEditor(String program, List<String> arguments) async {
  final process = await Process.start(
    program,
    arguments,
    mode: ProcessStartMode.inheritStdio,
  );
  await process.exitCode;
}

Future<String> editDraft(
  String draft,
  List<String> command,
  Future<void> Function(Future<void> Function()) suspend,
  Future<void> Function(String, List<String>) run,
) async {
  final folder = await Directory.systemTemp.createTemp('chat-edit-');
  final file = File.fromUri(folder.uri.resolve('draft.txt'));
  try {
    await file.writeAsString(draft);
    await suspend(() => run(command.first, [...command.skip(1), file.path]));
    return await file.exists() ? await file.readAsString() : draft;
  } finally {
    await folder.delete(recursive: true);
  }
}
