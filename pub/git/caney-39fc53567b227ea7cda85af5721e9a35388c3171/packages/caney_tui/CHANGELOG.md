# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- A finished line wider than the window is written whole and the terminal wraps it: a copy has no line end of ours in it, and a new width
  wraps it anew. One with a hanging indent is still broken by the renderer.
- `TerminalProgram(inputEnded:)`: called once no stroke can come any more, so that a question nobody can answer is refused.
- `diffLines` and `DiffWords`: two texts compared, or a unified diff, as lines to say yes to. `Style.added`, `addedPart`, `removed` and
  `removedPart`.
- A line that begins with `│ ` keeps its bar on every row it wraps to.
- `CompletionList`: what may complete the word being written, under an `InputLine`, and `InputLine.replaceFrom` to put it in.
- `statusLine` and `StatusPart`: parts on one row, the least important left out first.
- `NumberedList`: a list in plain lines, answered by a number.
- `Style.dim` and `Style.warning`. The detail of a `PickList` row is dim.
- `TerminalProgram.suspend`: the terminal given to another program for a while, such as an editor.
- `Stroke.focus`: the terminal's window coming to the front and leaving it.
- `TerminalProgram.bell` and `osc`: the bell, a notice or the title, never inside a frame.
- `rowsOf`: how many rows lines take, wrapped as the renderer wraps them.
- `InputLine.press(confirm: false)`: Enter breaks the line, for while the app cannot take the text.
- `PickList`: a long list narrowed by typing, with headings, on a few rows.
- `TerminalProgram`, `Renderer`, `Stroke`, `KeyTable`, `Choice` and `InputLine`: a program in a terminal, in plain Dart.
