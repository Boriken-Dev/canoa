import 'dart:async';
import 'dart:convert';

import 'package:canoa_terminal/host_run.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:test/test.dart';

void main() {
  test('a plain list is numbered lines, and a number chooses one', () async {
    final input = StreamController<List<int>>();
    final out = StringBuffer();
    final drive = TerminalDrive(
      bytes: input.stream,
      write: out.write,
      raw: () => () {},
      measure: () => (columns: 40, rows: 12),
      sigint: const Stream<void>.empty(),
      sigterm: const Stream<void>.empty(),
      sighup: const Stream<void>.empty(),
      resized: const Stream<void>.empty(),
      windows: false,
      terminal: false,
      term: 'dumb',
      frame: Duration.zero,
    );
    final chosen = pickLines(
      plain: true,
      title: 'Agents',
      labels: const ['Echo', 'Other'],
      drive: drive,
    );
    for (var i = 0; i < 50 && !out.toString().contains('Echo'); i++) {
      await Future<void>.delayed(Duration.zero);
    }
    input.add(utf8.encode('2\n'));
    expect(await chosen, 1);
    final text = out.toString();
    expect(text, isNot(contains('\x1b')));
    expect(text, contains('1  Echo'));
    expect(text, contains('2  Other'));
    await input.close();
  });
}
