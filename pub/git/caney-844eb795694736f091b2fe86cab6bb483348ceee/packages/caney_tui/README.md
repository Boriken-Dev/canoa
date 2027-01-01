# caney_tui

A program in a terminal: drawing, keys and the run of the program, in plain Dart. No Flutter. The words on the screen are the app's. The chord text is `package:caney_core/chords.dart`, the same text a shortcut table reads.

```yaml
dependencies:
  caney_tui:
    git:
      url: https://github.com/Boriken-Dev/caney.git
      path: packages/caney_tui
      ref: <commit>
```

```dart
final program = TerminalProgram(
  draw: (screen) => screen.draw(finished, live),
  press: (stroke) {},
);
exit(await program.run());
```

`example/main.dart` is a list, then a line, then the help of a key table. The API is in [AGENTS.md](AGENTS.md).
