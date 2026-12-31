import 'dart:async';
import 'dart:convert';
import 'dart:ffi';
import 'dart:io';
import 'dart:isolate';

import 'package:ffi/ffi.dart';

/// The bytes the person types. On Windows the read is our own, so it can be cancelled: a read that
/// Dart still owns can put the console modes back after they were restored.
Stream<List<int>> consoleBytes() {
  if (!Platform.isWindows || !stdin.hasTerminal) return stdin;
  final port = ReceivePort();
  final kernel = _kernel();
  final cancel = kernel
      .lookupFunction<
        Int32 Function(IntPtr, Pointer<Void>),
        int Function(int, Pointer<Void>)
      >('CancelIoEx');
  final handle = kernel
      .lookupFunction<IntPtr Function(Int32), int Function(int)>(
        'GetStdHandle',
      );
  late Future<Isolate> reader;
  late StreamController<String> chunks;
  chunks = StreamController<String>(
    onListen: () {
      reader = Isolate.spawn(_readConsole, port.sendPort);
      port.listen((value) {
        if (value is String) {
          chunks.add(value);
        } else {
          chunks.close();
        }
      });
    },
    onCancel: () async {
      port.close();
      final isolate = await reader;
      isolate.kill(priority: Isolate.immediate);
      cancel(handle(-10), nullptr);
    },
  );
  return chunks.stream.transform(utf8.encoder);
}

void _readConsole(SendPort sink) {
  final kernel = _kernel();
  final read = kernel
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
  final input = kernel
      .lookupFunction<IntPtr Function(Int32), int Function(int)>(
        'GetStdHandle',
      )(-10);
  using((arena) {
    const length = 1024;
    final data = arena<Uint16>(length);
    final count = arena<Uint32>();
    while (read(input, data, length, count, nullptr) != 0 && count.value > 0) {
      sink.send(String.fromCharCodes(data.asTypedList(count.value)));
    }
    sink.send(null);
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
