/// A program in a terminal: drawing, keys and the run of the program, in plain Dart.
library;

export 'src/key_table.dart' show KeySpec, KeyTable;
export 'src/keys.dart' show Stroke, strokes;
export 'src/pick_list.dart' show PickItem, PickList;
export 'src/pieces.dart' show Choice, InputLine;
export 'src/program.dart' show ProgramScreen, TerminalDrive, TerminalProgram;
export 'src/renderer.dart'
    show
        Line,
        Renderer,
        Span,
        Style,
        TerminalSize,
        cells,
        clean,
        disclose,
        oneRow,
        rowsOf;
