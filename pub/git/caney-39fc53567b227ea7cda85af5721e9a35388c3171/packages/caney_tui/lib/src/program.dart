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
    this.still,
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

  /// Completes once [bytes] is paused and nothing reads any more. Null when a pause does that at once.
  final Future<void> Function()? still;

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
/// [draw] paints one frame. [press] takes one stroke and may be async. [inputEnded] is called once
/// no stroke can come any more, after the last was given to [press]: a question still open, or asked
/// later, will have no answer. [farewell] is the last lines; with none, an error is its own first line, cleaned, and a clean exit adds nothing.
/// [plain] asks for plain lines. An output that is not a terminal, and `TERM=dumb`, are plain
/// whatever [plain] says. [run] returns the exit code and does not call `exit`.
final class TerminalProgram {
  TerminalProgram({
    required void Function(ProgramScreen screen) draw,
    required FutureOr<void> Function(Stroke stroke) press,
    FutureOr<void> Function()? inputEnded,
    List<Line> Function(Object? error)? farewell,
    bool plain = false,
  }) : this._(null, draw, press, inputEnded, farewell, plain);

  /// [drive] stands in for the console, so a test never touches the real one.
  TerminalProgram.drive(
    TerminalDrive drive, {
    required void Function(ProgramScreen screen) draw,
    required FutureOr<void> Function(Stroke stroke) press,
    FutureOr<void> Function()? inputEnded,
    List<Line> Function(Object? error)? farewell,
    bool plain = false,
  }) : this._(drive, draw, press, inputEnded, farewell, plain);

  TerminalProgram._(
    this._given,
    this._draw,
    this._press,
    this._inputEndedCall,
    this._farewell,
    this._plainAsked,
  );

  final TerminalDrive? _given;
  final void Function(ProgramScreen screen) _draw;
  final FutureOr<void> Function(Stroke stroke) _press;
  final FutureOr<void> Function()? _inputEndedCall;
  final List<Line> Function(Object? error)? _farewell;
  final bool _plainAsked;

  Renderer? _renderer;
  ProgramScreen? _screen;
  Timer? _frame;
  var _frameEvery = const Duration(milliseconds: 16);
  var _ended = false;

  TerminalDrive? _drive;
  StreamSubscription<Object?>? _input;
  void Function()? _restore;

  /// Set while another program has the terminal ([suspend]).
  Completer<void>? _away;

  /// A terminate or hang-up signal came: nothing is waited for.
  var _stopped = Completer<void>();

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
    if (_away != null) return;
    _frame ??= Timer(_frameEvery, () {
      _frame = null;
      _paint();
    });
  }

  /// Ends [run] with [code], 0 unless another end won already. While [suspend] has given the terminal
  /// away, [run] ends when it is back.
  void leave([int code = 0]) => _end(code);

  /// Gives the terminal to [work], an editor for example, and takes it back when that is done,
  /// whether it returned or threw.
  ///
  /// Before [work] begins the live lines are off the screen, the modes are as they were before [run],
  /// and nothing reads the keys. Until it is done nothing is painted, a stroke already read waits, and
  /// an interrupt is only the other program's. Throws a [StateError] when the program is not running
  /// or the terminal is given away already.
  Future<T> suspend<T>(FutureOr<T> Function() work) async {
    final renderer = _renderer, drive = _drive;
    if (_ended || renderer == null || drive == null) {
      throw StateError('The program is not running.');
    }
    if (_away != null) throw StateError('The terminal is given away already.');
    final away = _away = Completer<void>();
    _frame?.cancel();
    _frame = null;
    _stale = true;
    try {
      renderer.draw(const [], const []);
      renderer.restore();
      _input?.pause();
      await drive.still?.call();
      if (_given == null) await stdout.flush();
      _restore?.call();
      if (_stopped.isCompleted) throw StateError('The program is not running.');
      return await work();
    } finally {
      if (!_stopped.isCompleted) {
        try {
          // The other program may have left modes of its own.
          _restore?.call();
          if (!_ended) {
            if (!renderer.plain) _restore = drive.raw();
            renderer.size = drive.measure();
            renderer.start();
            _input?.resume();
          }
        } catch (error) {
          _end(1, error);
        }
      }
      _away = null;
      away.complete();
      _paint();
    }
  }

  /// Rings the terminal's bell. False where [osc] would be.
  bool bell() => _send('\x07');

  /// Writes one operating system command, between two frames: `9;text` and `777;notify;title;text`
  /// are notices, `2;text` is the window's title. What could end the command early is taken out of
  /// [command]. A terminal that does not know it ignores it.
  ///
  /// False, and nothing written, in plain mode, while the terminal is given away ([suspend]), and when
  /// the program is not running.
  bool osc(String command) =>
      _send('\x1b]${clean(command).replaceAll(RegExp(r'[\t\n]'), ' ')}\x07');

  bool _send(String sequence) {
    final renderer = _renderer;
    if (_ended || renderer == null || renderer.plain || _away != null) {
      return false;
    }
    renderer.write(sequence);
    return true;
  }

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
    if (_ended || screen == null || _away != null) return;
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
    _drive = drive;
    _frameEvery = drive.frame;
    _done = Completer<void>();
    _stopped = Completer<void>();
    _ended = false;
    _stale = false;
    _working = 0;
    _inputEnded = false;
    _code = 0;
    _error = null;
    final signals = <StreamSubscription<void>>[];
    Timer? resize;
    try {
      if (!plain) _restore = drive.raw();
      renderer.start();
      if (plain) {
        _input = _lines(drive);
      } else {
        _input = strokes(drive.bytes).listen(
          _deliver,
          onError: (Object error) => _end(1, error),
          onDone: _inputDone,
        );
      }
      signals.add(
        drive.sigint.listen((_) {
          if (_away != null) return;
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
        signals.add(drive.sigterm.listen((_) => _stop()));
        signals.add(drive.sighup.listen((_) => _stop()));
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
      _ended = true;
      if (_away case final away?) {
        await Future.any([away.future, _stopped.future]);
      }
      // Another program still has the terminal: its modes and its screen are not touched.
      final gone = _away != null;
      _frame?.cancel();
      _frame = null;
      resize?.cancel();
      for (final signal in signals) {
        unawaited(signal.cancel());
      }
      try {
        if (_stale && !gone) _draw(screen);
      } catch (_) {
        // The way it ended is settled already.
      }
      try {
        if (!gone) renderer.draw(_closing(), const []);
      } catch (_) {
        // The screen is still put back.
      } finally {
        if (!gone) renderer.restore();
        try {
          if (!gone) _restore?.call();
        } finally {
          await _cancel(_input);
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
      _drive = null;
      _input = null;
      _restore = null;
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

  void _deliver(Stroke stroke) => _handle(() => _press(stroke));

  void _handle(FutureOr<void> Function() work) {
    if (_ended) return;
    _working++;
    unawaited(
      Future<void>(() async {
            while (_away != null) {
              await _away!.future;
            }
            if (_ended) return;
            _stale = true;
            await work();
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

  void _stop() {
    _end(0);
    if (!_stopped.isCompleted) _stopped.complete();
  }

  void _inputDone() {
    _inputEnded = true;
    if (_inputEndedCall case final call?) _handle(call);
    if (_working == 0) _end(0);
  }

  void _finished() {
    _working--;
    if (_inputEnded && _working == 0) _end(0);
  }

  void _resize(TerminalDrive drive) {
    final renderer = _renderer;
    if (_ended || renderer == null || _away != null) return;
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
  final input = consoleInput();
  return TerminalDrive(
    bytes: input.bytes,
    still: input.still,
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
