import 'dart:async';
import 'dart:convert';
import 'dart:ffi';
import 'dart:io';
import 'dart:isolate';

import 'package:ffi/ffi.dart';

/// The bytes the person types, and a function that completes once they are paused and no read is
/// under way: until then a key meant for another program could be taken here.
///
/// On Windows the read is our own, so it can be stopped: a read that Dart still owns can put the
/// console modes back after they were restored, and goes on through a pause.
({Stream<List<int>> bytes, Future<void> Function() still}) consoleInput() {
  if (!Platform.isWindows || !stdin.hasTerminal) {
    return (bytes: stdin, still: () async {});
  }
  final kernel = _kernel();
  final event = kernel
      .lookupFunction<
        IntPtr Function(Pointer<Void>, Int32, Int32, Pointer<Void>),
        int Function(Pointer<Void>, int, int, Pointer<Void>)
      >('CreateEventW');
  final set = kernel.lookupFunction<Int32 Function(IntPtr), int Function(int)>(
    'SetEvent',
  );
  final close = kernel
      .lookupFunction<Int32 Function(IntPtr), int Function(int)>('CloseHandle');
  late StreamController<String> chunks;
  Future<void> Function()? stop;
  var stopped = Future<void>.value();

  void start() {
    final port = ReceivePort();
    final ended = Completer<void>();
    final enough = event(nullptr, 1, 0, nullptr);
    var wanted = true;
    Isolate.spawn(_readConsole, (port.sendPort, enough), onExit: port.sendPort);
    port.listen((value) {
      if (value is String) {
        // What was typed before a pause is kept by the paused stream.
        if (chunks.hasListener) chunks.add(value);
        return;
      }
      port.close();
      close(enough);
      ended.complete();
      if (wanted) chunks.close();
    });
    stop = () {
      wanted = false;
      if (!ended.isCompleted) set(enough);
      // A line begun in a plain run is read to its end.
      return Future.any([
        ended.future,
        Future<void>.delayed(const Duration(milliseconds: 500)),
      ]);
    };
  }

  Future<void> end() {
    final now = stop;
    stop = null;
    return now == null ? stopped : stopped = now();
  }

  chunks = StreamController<String>(
    onListen: start,
    onPause: end,
    onResume: () => stopped.then((_) {
      if (stop == null && chunks.hasListener && !chunks.isPaused) start();
    }),
    onCancel: end,
  );
  return (bytes: chunks.stream.transform(utf8.encoder), still: () => stopped);
}

/// Ends with its isolate: when the input does, or when the event it is given is set.
///
/// Nothing is read before a key is there. ReadConsole would wait inside the system, and after
/// CancelIoEx the system still gives the next key to the read that was cancelled. Where the console
/// makes lines (a plain run), the system's own read takes over at a line's first key.
void _readConsole((SendPort, int) given) {
  final (sink, enough) = given;
  final kernel = _kernel();
  final wait = kernel
      .lookupFunction<
        Uint32 Function(Uint32, Pointer<IntPtr>, Int32, Uint32),
        int Function(int, Pointer<IntPtr>, int, int)
      >('WaitForMultipleObjects');
  int Function(int, Pointer<Uint16>, int, Pointer<Uint32>) records(
    String name,
  ) =>
      kernel.lookupFunction<
        Int32 Function(IntPtr, Pointer<Uint16>, Uint32, Pointer<Uint32>),
        int Function(int, Pointer<Uint16>, int, Pointer<Uint32>)
      >(name);
  final peek = records('PeekConsoleInputW');
  final take = records('ReadConsoleInputW');
  final line = kernel
      .lookupFunction<
        Int32 Function(
          IntPtr,
          Pointer<Uint16>,
          Uint32,
          Pointer<Uint32>,
          Pointer<Void>,
        ),
        int Function(int, Pointer<Uint16>, int, Pointer<Uint32>, Pointer<Void>)
      >('ReadConsoleW');
  final mode = kernel
      .lookupFunction<
        Int32 Function(IntPtr, Pointer<Uint32>),
        int Function(int, Pointer<Uint32>)
      >('GetConsoleMode');
  final input = kernel
      .lookupFunction<IntPtr Function(Int32), int Function(int)>(
        'GetStdHandle',
      )(-10);
  // A Ctrl+Space comes as the key that this names, with no character.
  final keyOf = DynamicLibrary.open(
    'user32.dll',
  ).lookupFunction<Int16 Function(Uint16), int Function(int)>('VkKeyScanW');
  final zero = keyOf(0) & 0xff;
  using((arena) {
    // INPUT_RECORD in 16-bit units: the kind at 0, then for a key whether it is down at 2, how
    // often at 4, which at 5, its UTF-16 unit at 7 and what is held with it at 8.
    const length = 512, size = 10, key = 1, alt = 0x12, control = 0xc;
    const held = {0x10, 0x11, alt, 0x14};
    final buffer = arena<Uint16>(length * size);
    final data = buffer.asTypedList(length * size);
    final count = arena<Uint32>();
    final handles = arena<IntPtr>(2)
      ..[0] = enough
      ..[1] = input;
    while (wait(2, handles, 0, 0xffffffff) == 1) {
      if (mode(input, count) == 0) return;
      if (count.value & 2 != 0) {
        if (peek(input, buffer, 1, count) == 0) return;
        if (count.value == 0) continue;
        if (data[0] != key || data[2] == 0 || held.contains(data[5])) {
          take(input, buffer, 1, count);
          continue;
        }
        if (line(input, buffer, length * size, count, nullptr) == 0) return;
        if (count.value > 0) {
          sink.send(String.fromCharCodes(data.take(count.value)));
        }
        continue;
      }
      if (take(input, buffer, length, count) == 0) return;
      final units = <int>[];
      for (var at = 0; at < count.value * size; at += size) {
        if (data[at] != key) continue;
        final which = data[at + 5], unit = data[at + 7];
        // A character written by its number comes as Alt goes up. Key 0 is text of the terminal's.
        final typed = data[at + 2] != 0
            ? unit != 0 ||
                  which == 0 ||
                  (which == zero && data[at + 8] & control != 0)
            : which == alt && unit != 0;
        if (!typed) continue;
        for (var i = data[at + 4]; i > 0; i--) {
          units.add(unit);
        }
      }
      if (units.isNotEmpty) sink.send(String.fromCharCodes(units));
    }
  });
}

DynamicLibrary? _kernel32;

DynamicLibrary _kernel() => _kernel32 ??= DynamicLibrary.open('kernel32.dll');

/// What the system's program for terminal modes answers, null where it is not there.
String? _stty(String arguments) {
  try {
    final done = Process.runSync('sh', ['-c', 'stty $arguments < /dev/tty']);
    return done.exitCode == 0 ? (done.stdout as String).trim() : null;
  } on ProcessException {
    return null;
  }
}

/// Raw input, and the function that puts the modes back. Echo and line mode are not enough: a
/// terminal also has to deliver the keys that would otherwise be signals.
void Function() rawConsole() {
  final undo = <void Function()>[];
  void restore() {
    for (final reset in undo.reversed) {
      try {
        reset();
      } on StdinException {
        // The next one still has to run.
      }
    }
  }

  try {
    if (Platform.isWindows) {
      final kernel = _kernel();
      final get = kernel
          .lookupFunction<
            Int32 Function(IntPtr, Pointer<Uint32>),
            int Function(int, Pointer<Uint32>)
          >('GetConsoleMode');
      final set = kernel
          .lookupFunction<
            Int32 Function(IntPtr, Uint32),
            int Function(int, int)
          >('SetConsoleMode');
      final handle = kernel
          .lookupFunction<IntPtr Function(Int32), int Function(int)>(
            'GetStdHandle',
          );
      using((arena) {
        final mode = arena<Uint32>();
        void change(int id, int clear, int enable) {
          final file = handle(id);
          if (get(file, mode) == 0) throw StdinException('GetConsoleMode');
          final original = mode.value;
          if (set(file, (original & ~clear) | enable) == 0) {
            throw StdinException('SetConsoleMode');
          }
          undo.add(() => set(file, original));
        }

        // Processed, line and echo input off. VT input and processed VT output on.
        if (stdin.hasTerminal) change(-10, 7, 0x200);
        if (stdout.hasTerminal) change(-11, 0, 5);
      });
    } else if (stdin.hasTerminal) {
      // With signals on, Ctrl+C would also reach a program this one started in the same terminal.
      // Off, it is a key, and so are the keys that would suspend the program or stop its output.
      // Put the modes back through the terminal itself: by then standard input is closed, and
      // Dart's own switches fail on it.
      if (_stty('-g') case final saved?) {
        undo.add(() => _stty(saved));
        _stty('-isig -ixon -icanon -echo min 1 time 0');
      } else {
        stdin.echoMode = false;
        stdin.lineMode = false;
        undo.add(() {
          stdin.lineMode = true;
          stdin.echoMode = true;
        });
      }
    }
    return restore;
  } catch (_) {
    restore();
    rethrow;
  }
}
