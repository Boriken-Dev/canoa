import 'dart:convert';

import 'package:caney/caney.dart';
import 'package:caney/terminal.dart';
import 'package:material_ui/material_ui.dart';

import '../entry.dart';

const terminalEntries = [
  GalleryEntry(
    'terminal',
    'Terminal',
    widgets: {'TerminalScreenView'},
    builder: terminal,
    padded: false,
  ),
  GalleryEntry(
    'terminal_panes',
    'Two terminals, light',
    widgets: {'TerminalScreenView', 'SplitPane'},
    builder: terminalPanes,
    padded: false,
  ),
];

//> terminal
Widget terminal(BuildContext context) => const Shell();

/// Keeps a terminal as long as it is shown. An app keeps it with the connection it is for.
class Shell extends StatefulWidget {
  const Shell({super.key});

  @override
  State<Shell> createState() => _ShellState();
}

class _ShellState extends State<Shell> {
  late final screen = TerminalScreen(
    // What is typed goes to a program, and what it prints comes back; this one only repeats it.
    onInput: (bytes) => print(utf8.decode(bytes).replaceAll('\r', '\r\n\$ ')),
    onSize: (columns, rows) {}, // the program is told
  );
  double size = TerminalScreenView.normalFontSize;

  void print(String text) => screen.add(utf8.encode(text));

  @override
  void initState() {
    super.initState();
    print(
      '\$ ls --color\r\n'
      '\x1b[1;34mlib\x1b[0m  \x1b[1;34mtest\x1b[0m  \x1b[32mbuild.sh\x1b[0m  pubspec.yaml\r\n'
      '\$ flutter test\r\n'
      '\x1b[32m00:04 +128\x1b[0m: All tests passed!\r\n'
      'More: \x1b]8;;https://flutter.dev/testing\x07how to test\x1b]8;;\x07\r\n'
      '\$ ',
    );
  }

  @override
  void dispose() {
    screen.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => TerminalScreenView(
    screen,
    label: 'Shell',
    fontSize: size,
    onFontSize: (wanted) => setState(() => size = wanted),
  );
}
//<

//> terminal_panes
Widget terminalPanes(BuildContext context) => Theme(
  data: Theme.of(context).copyWith(
    extensions: [...Theme.of(context).extensions.values, TerminalLook.light],
  ),
  child: const SplitPane(size: 340, first: Shell(), second: Shell()),
);
//<
