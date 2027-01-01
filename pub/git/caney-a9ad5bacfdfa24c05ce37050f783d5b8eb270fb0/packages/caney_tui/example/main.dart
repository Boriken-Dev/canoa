import 'dart:io';

import 'package:caney_tui/caney_tui.dart';

/// A list, then a line. What was entered stays. `/` shows the keys. Ctrl+D leaves.
void main() async {
  const labels = ['north', 'south', 'east'];
  final choice = Choice(labels);
  final input = InputLine(prompt: '> ');
  final done = <Line>[];
  final keys = KeyTable([
    const KeySpec(id: 'leave', what: 'Leave', keys: 'Ctrl+D'),
    const KeySpec(id: 'stop', what: 'Stop', keys: 'Ctrl+C'),
    const KeySpec(id: 'help', what: 'Help', keys: '/'),
  ]);
  var choosing = true;
  var help = false;
  var sent = 0;
  late final TerminalProgram program;
  program = TerminalProgram(
    plain: false,
    draw: (screen) {
      final live = <Line>[
        if (choosing) ...choice.lines() else ...input.lines(),
        if (help)
          for (final row in keys.help) [Span('${row.keys}  ${row.what}')],
      ];
      screen.draw(done.skip(sent), live);
      sent = done.length;
    },
    press: (stroke) {
      switch (keys.idOf(stroke)) {
        case 'leave' || 'stop':
          program.leave();
          return;
        case 'help':
          help = !help;
          return;
      }
      if (choosing) {
        final picked = choice.press(stroke);
        if (picked != null) {
          done.add([Span(labels[picked])]);
          choosing = false;
        }
      } else {
        final text = input.press(stroke);
        if (text != null) done.add([Span(text)]);
      }
    },
  );
  exit(await program.run());
}
