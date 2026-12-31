# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- `rowsOf`: how many rows lines take, wrapped as the renderer wraps them.
- `InputLine.press(confirm: false)`: Enter breaks the line, for while the app cannot take the text.
- `PickList`: a long list narrowed by typing, with headings, on a few rows.
- `TerminalProgram`, `Renderer`, `Stroke`, `KeyTable`, `Choice` and `InputLine`: a program in a terminal, in plain Dart.
