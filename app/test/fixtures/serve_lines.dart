import 'dart:async';
import 'dart:convert';
import 'dart:io';

/// What `canoa serve` printed up to its `ready` line, one decoded line each (the entries, then whatever the host adds before
/// ready, such as the line that says what is not set up).
///
/// The rest of the output is still read: a host whose standard output is closed ends when it next writes, so a test that stops
/// reading after the lines it wants races the host's own last line.
Future<List<Map<String, dynamic>>> readServeLines(Process process, {Duration within = const Duration(seconds: 30)}) {
  final lines = <Map<String, dynamic>>[];
  final ready = Completer<List<Map<String, dynamic>>>();
  process.stdout.transform(utf8.decoder).transform(const LineSplitter()).listen((line) {
    if (ready.isCompleted) return;
    final entry = jsonDecode(line) as Map<String, dynamic>;
    lines.add(entry);
    if (entry['ready'] == true) ready.complete(lines);
  }, onDone: () {
    if (!ready.isCompleted) ready.completeError(StateError('the host ended before it was ready'));
  });
  return ready.future.timeout(within);
}
