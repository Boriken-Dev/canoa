import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:caney_core/chords.dart';

import 'console.dart';
import 'keys.dart';
import 'renderer.dart';

/// What [TerminalProgram] calls to paint. [draw] is the whole screen for this frame.
final class ProgramScreen {
  ProgramScreen._(this._renderer);

  final Renderer _renderer;

  TerminalSize get size => _renderer.size;

  void draw(Iterable<Line> finished, Iterable<Line> live) =>
      _renderer.draw(finished, live);
}

/// The console, stood in for by a test. A program uses [TerminalProgram.new], which takes the real one.
final class TerminalDrive {
  const TerminalDrive({
    required this.bytes,
    required this.write,
    required this.raw,
    required this.measure,
    this.sigint = const Stream<void>.empty(),
    this.sigterm = const Stream<void>.empty(),
    this.sighup = const Stream<void>.empty(),
    this.resized = const Stream<void>.empty(),
    this.windows = false,
    this.terminal = true,
    this.noColor = false,
    this.term,
    this.frame = const Duration(milliseconds: 16),
  });

  /// The bytes the person types.
  final Stream<List<int>> bytes;

  final void Function(String text) write;

  /// Puts the console into raw mode and returns the function that puts it back.
  final void Function() Function() raw;

  final TerminalSize Function() measure;
  final Stream<void> sigint;
  final Stream<void> sigterm;
  final Stream<void> sighup;
  final Stream<void> resized;

  /// When set, size is polled: this system has no resize signal. Only the real console polls.
  final bool windows;

  final bool terminal;
  final bool noColor;
  final String? term;

  /// The least time between paints from [TerminalProgram.redraw].
  final Duration frame;
}

/// A program in a terminal: raw input, a screen, and the modes put back however it ends.
///
/// [draw] paints one frame. [press] takes one stroke and may be async. [farewell] is the last
/// lines; with none, an error is its own first line, cleaned, and a clean exit adds nothing.
/// [plain] asks for plain lines. An output that is not a terminal, and `TERM=dumb`, are plain
/// whatever [plain] says. [run] returns the exit code and does not call `exit`.
final class TerminalProgram {
  TerminalProgram({
    required void Function(ProgramScreen screen) draw,
    required FutureOr<void> Function(Stroke stroke) press,
    List<Line> Function(Object? error)? farewell,
    bool plain = false,
  }) : this._(null, draw, press, farewell, plain);

  /// [drive] stands in for the console, so a test never touches the real one.
  TerminalProgram.drive(
    TerminalDrive drive, {
    required void Function(ProgramScreen screen) draw,
    required FutureOr<void> Function(Stroke stroke) press,
    List<Line> Function(Object? error)? farewell,
    bool plain = false,
  }) : this._(drive, draw, press, farewell, plain);

  TerminalProgram._(
    this._given,
    this._draw,
    this._press,
    this._farewell,
    this._plainAsked,
  );

  final TerminalDrive? _given;
  final void Function(ProgramScreen screen) _draw;
  final FutureOr<void> Function(Stroke stroke) _press;
  final List<Line> Function(Object? error)? _farewell;
  final bool _plainAsked;

  Renderer? _renderer;
  ProgramScreen? _screen;
  Timer? _frame;
  var _frameEvery = const Duration(milliseconds: 16);
  var _ended = false;

  /// Something may have changed since the last paint.
  var _stale = false;

  /// The start and the presses not finished yet. The end of the input waits for them.
  var _working = 0;
  var _inputEnded = false;
  var _code = 0;
  Object? _error;
  Completer<void>? _done;

  /// Paints on the next frame, and at most once per frame.
  void redraw() {
    if (_ended || _renderer == null) return;
    _stale = true;
    _frame ??= Timer(_frameEvery, () {
      _frame = null;
      _paint();
    });
  }

  /// Ends [run] with [code], 0 unless another end won already.
  void leave([int code = 0]) => _end(code);

  void _end(int code, [Object? error]) {
    if (_ended) return;
    _ended = true;
    _code = code;
    if (error != null) _error = error;
    final done = _done;
    if (done != null && !done.isCompleted) done.complete();
  }

  void _paint() {
    final screen = _screen;
    if (_ended || screen == null) return;
    _stale = false;
    try {
      _draw(screen);
    } catch (error) {
      _end(1, error);
    }
  }

  /// The exit code: 1 after an error. The console's modes and the screen are put back before this
  /// waits for a read that may never end.
  Future<int> run({FutureOr<void> Function()? start}) {
    final result = Completer<int>();
    runZonedGuarded(
      () {
        unawaited(
          _run(start).then(
            (code) {
              if (!result.isCompleted) result.complete(code);
            },
            onError: (Object error, StackTrace stack) {
              _end(1, error);
              if (!result.isCompleted) result.complete(1);
            },
          ),
        );
      },
      (error, stack) {
        // Unblock run. The code is returned after the screen and the modes are put back.
        _end(1, error);
      },
    );
    return result.future;
  }

  Future<int> _run(FutureOr<void> Function()? start) async {
    final real = _given == null;
    final drive = _given ?? _realDrive();
    final plain = _plainAsked || !drive.terminal || drive.term == 'dumb';
    final size = drive.measure();
    final renderer = plain
        ? Renderer.plain(drive.write, size: size)
        : Renderer(
            drive.write,
            size,
            color: !drive.noColor && drive.term != 'dumb',
          );
    final screen = ProgramScreen._(renderer);
    _renderer = renderer;
    _screen = screen;
    _frameEvery = drive.frame;
    _done = Completer<void>();
    _ended = false;
    _stale = false;
    _working = 0;
    _inputEnded = false;
    _code = 0;
    _error = null;
    StreamSubscription<Stroke>? keys;
    StreamSubscription<String>? lines;
    final signals = <StreamSubscription<void>>[];
    Timer? resize;
    void Function()? restore;
    try {
      if (!plain) restore = drive.raw();
      renderer.start();
      if (plain) {
        lines = _lines(drive);
      } else {
        keys = strokes(drive.bytes).listen(
          _deliver,
          onError: (Object error) => _end(1, error),
          onDone: _inputDone,
        );
      }
      signals.add(
        drive.sigint.listen((_) {
          _deliver(const Stroke.chord(Chord('C', control: true)));
        }),
      );
      if (!plain) {
        signals.add(drive.resized.listen((_) => _resize(drive)));
        if (real && drive.windows && drive.terminal) {
          resize = Timer.periodic(
            const Duration(milliseconds: 150),
            (_) => _resize(drive),
          );
        }
      }
      // Windows has no SIGTERM, SIGHUP or SIGWINCH to watch.
      if (!drive.windows) {
        signals.add(drive.sigterm.listen((_) => _end(0)));
        signals.add(drive.sighup.listen((_) => _end(0)));
      }
      if (start != null) {
        // A start that never ends must not keep the person in.
        _working++;
        await Future.any([Future<void>.sync(start), _done!.future]);
        _finished();
      }
      if (!_ended) _paint();
      await _done!.future;
    } catch (error) {
      _end(1, error);
    } finally {
      _frame?.cancel();
      _frame = null;
      _ended = true;
      resize?.cancel();
      for (final signal in signals) {
        unawaited(signal.cancel());
      }
      try {
        if (_stale) _draw(screen);
      } catch (_) {
        // The way it ended is settled already.
      }
      try {
        renderer.draw(_closing(), const []);
      } catch (_) {
        // The screen is still put back.
      } finally {
        renderer.restore();
        try {
          restore?.call();
        } finally {
          await _cancel(keys ?? lines);
          if (real) {
            try {
              await stdout.flush().timeout(const Duration(milliseconds: 200));
            } catch (_) {
              // The modes are already back.
            }
          }
        }
      }
      _renderer = null;
      _screen = null;
    }
    return _code;
  }

  StreamSubscription<String> _lines(TerminalDrive drive) => drive.bytes
      .transform(const Utf8Decoder(allowMalformed: true))
      .transform(const LineSplitter())
      .listen(
        (line) {
          _deliver(Stroke.typed(line));
          _deliver(const Stroke.chord(Chord('Enter')));
        },
        onError: (Object error) => _end(1, error),
        onDone: _inputDone,
      );

  List<Line> _closing() {
    final error = _error;
    if (_farewell != null) return _farewell(error);
    if (error == null) return const [];
    final text = clean('$error'.split('\n').first);
    return text.isEmpty
        ? const []
        : [
            [Span(text)],
          ];
  }

  void _deliver(Stroke stroke) {
    if (_ended) return;
    _working++;
    unawaited(
      Future<void>(() {
            if (_ended) return null;
            _stale = true;
            return _press(stroke);
          })
          .then<void>((_) {
            redraw();
            _finished();
          })
          .catchError((Object error, StackTrace stack) {
            _end(1, error);
          }),
    );
  }

  void _inputDone() {
    _inputEnded = true;
    if (_working == 0) _end(0);
  }

  void _finished() {
    _working--;
    if (_inputEnded && _working == 0) _end(0);
  }

  void _resize(TerminalDrive drive) {
    final renderer = _renderer;
    if (_ended || renderer == null) return;
    final next = drive.measure();
    if (next == renderer.size) return;
    renderer.size = next;
    _paint();
  }

  /// Cancelled after the modes are back, and not waited on past a moment: the read may never end.
  Future<void> _cancel(StreamSubscription<Object?>? input) async {
    if (input == null) return;
    try {
      await input.cancel().timeout(const Duration(milliseconds: 200));
    } catch (_) {
      // A read that never ends must not keep the modes.
    }
  }
}

TerminalDrive _realDrive() {
  final windows = Platform.isWindows;
  Stream<void> watch(ProcessSignal signal) => signal.watch().map((_) {});
  return TerminalDrive(
    bytes: consoleBytes(),
    write: stdout.write,
    raw: rawConsole,
    measure: _measure,
    sigint: watch(ProcessSignal.sigint),
    sigterm: windows
        ? const Stream<void>.empty()
        : watch(ProcessSignal.sigterm),
    sighup: windows ? const Stream<void>.empty() : watch(ProcessSignal.sighup),
    resized: windows
        ? const Stream<void>.empty()
        : watch(ProcessSignal.sigwinch),
    windows: windows,
    terminal: _hasTerminal,
    noColor: Platform.environment.containsKey('NO_COLOR'),
    term: Platform.environment['TERM'],
  );
}

bool get _hasTerminal {
  try {
    return stdout.hasTerminal;
  } on StdoutException {
    return false;
  }
}

TerminalSize _measure() {
  try {
    if (stdout.hasTerminal) {
      return (
        columns: stdout.terminalColumns.clamp(1, 10000),
        rows: stdout.terminalLines.clamp(1, 10000),
      );
    }
  } on StdoutException {
    // A console can have no size while it is minimized.
  }
  return (columns: 80, rows: 24);
}
