import 'dart:async';
import 'dart:convert';

import 'package:caney_core/chords.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:test/test.dart';

/// A console stood in for. Nothing here reads or writes the real one.
class Rig {
  Rig({
    this.terminal = true,
    this.noColor = false,
    this.term,
    this.windows = false,
    this.hang = false,
    this.frame = Duration.zero,
  }) {
    input = StreamController<List<int>>(
      onCancel: () {
        order.add('cancel');
        if (hang) return Completer<void>().future;
      },
    );
  }

  final bool terminal;
  final bool noColor;
  final String? term;
  final bool windows;
  final bool hang;
  final Duration frame;
  late final StreamController<List<int>> input;
  final out = StringBuffer();
  final order = <String>[];
  final seen = <Stroke>[];
  final sigint = StreamController<void>();
  final sigterm = StreamController<void>();
  final sighup = StreamController<void>();
  final resized = StreamController<void>();
  var columns = 20;
  var rows = 6;
  var measures = 0;
  var restores = 0;

  TerminalDrive get drive => TerminalDrive(
    bytes: input.stream,
    write: out.write,
    raw: () {
      order.add('raw');
      return () {
        restores++;
        order.add('restore');
      };
    },
    measure: () {
      measures++;
      return (columns: columns, rows: rows);
    },
    sigint: sigint.stream,
    sigterm: sigterm.stream,
    sighup: sighup.stream,
    resized: resized.stream,
    windows: windows,
    terminal: terminal,
    noColor: noColor,
    term: term,
    frame: frame,
  );

  TerminalProgram program({
    void Function(ProgramScreen screen)? draw,
    FutureOr<void> Function(Stroke stroke)? press,
    List<Line> Function(Object? error)? farewell,
    bool plain = false,
  }) => TerminalProgram.drive(
    drive,
    plain: plain,
    farewell: farewell,
    draw: draw ?? (screen) => screen.draw(const [], const []),
    press: press ?? seen.add,
  );
}

Future<void> until(bool Function() done) async {
  for (var i = 0; i < 30 && !done(); i++) {
    await Future<void>.delayed(Duration.zero);
  }
}

void main() {
  test(
    'leave returns the code, and the modes come back once before the read',
    () async {
      final rig = Rig();
      late final TerminalProgram program;
      program = rig.program(
        press: (stroke) {
          if (stroke.chord == const Chord('D', control: true)) program.leave(3);
        },
      );
      final pending = program.run();
      rig.input.add([4]);
      expect(await pending, 3);
      expect(rig.restores, 1);
      expect(
        rig.order.indexOf('restore'),
        lessThan(rig.order.indexOf('cancel')),
      );
      expect(rig.order.where((step) => step == 'restore'), ['restore']);
    },
  );

  test(
    'a read that never ends is not waited on, and still restores once',
    () async {
      final rig = Rig(hang: true);
      late final TerminalProgram program;
      program = rig.program(press: (_) => program.leave(0));
      final pending = program.run();
      rig.input.add([0x61]);
      expect(await pending, 0);
      expect(rig.restores, 1);
      expect(rig.order, ['raw', 'restore', 'cancel']);
    },
  );

  test('the input can stay open', () async {
    final rig = Rig();
    final program = rig.program();
    final pending = program.run(start: () => program.leave(2));
    expect(await pending, 2);
    expect(rig.input.hasListener, isFalse);
    expect(rig.restores, 1);
  });

  test(
    'an error in press is the exit, and its first line is the farewell',
    () async {
      final rig = Rig();
      final program = rig.program(press: (_) => throw StateError('nope\nmore'));
      final pending = program.run();
      rig.input.add([0x61]);
      expect(await pending, 1);
      expect(rig.out.toString(), contains('Bad state: nope'));
      expect(rig.out.toString(), isNot(contains('more')));
      expect(rig.restores, 1);
    },
  );

  test('an error after leave does not replace the code', () async {
    final rig = Rig();
    late final TerminalProgram program;
    program = rig.program(
      press: (_) {
        program.leave(2);
        throw StateError('after');
      },
    );
    final pending = program.run();
    rig.input.add([0x61]);
    expect(await pending, 2);
    expect(rig.out.toString(), isNot(contains('after')));
  });

  test('an async error in press leaves too', () async {
    final rig = Rig();
    final program = rig.program(
      press: (_) async {
        throw StateError('later');
      },
    );
    final pending = program.run();
    rig.input.add([0x61]);
    expect(await pending, 1);
    expect(rig.out.toString(), contains('Bad state: later'));
  });

  test(
    'an error in start leaves, and a farewell of the app replaces the line',
    () async {
      final rig = Rig();
      final program = rig.program(
        farewell: (error) => [
          [Span('bye $error')],
        ],
      );
      expect(await program.run(start: () => throw StateError('boom')), 1);
      expect(rig.out.toString(), contains('bye Bad state: boom'));
      expect(rig.restores, 1);
      expect(
        rig.order.indexOf('restore'),
        lessThan(rig.order.indexOf('cancel')),
      );
    },
  );

  test('Ctrl+C is a stroke, and a stop or a hang-up leaves', () async {
    final rig = Rig();
    final program = rig.program();
    final pending = program.run();
    rig.sigint.add(null);
    await until(() => rig.seen.isNotEmpty);
    expect(rig.seen.single, const Stroke.chord(Chord('C', control: true)));
    rig.sigterm.add(null);
    expect(await pending, 0);

    final hung = Rig();
    final other = hung.program();
    final again = other.run();
    hung.sighup.add(null);
    expect(await again, 0);
  });

  test(
    'Windows watches no stop signal, and a test drive does not poll',
    () async {
      final rig = Rig(windows: true);
      final program = rig.program();
      final pending = program.run(
        start: () async {
          await Future<void>.delayed(const Duration(milliseconds: 180));
          rig.sigterm.add(null);
          program.leave(5);
        },
      );
      expect(await pending, 5);
      expect(rig.measures, 1);
    },
  );

  test('leaving does not wait for a start that never ends', () async {
    final rig = Rig();
    late final TerminalProgram program;
    program = rig.program(press: (_) => program.leave(4));
    final pending = program.run(start: () => Completer<void>().future);
    rig.input.add([0x61]);
    expect(await pending, 4);
    expect(rig.restores, 1);
  });

  test('what a press finished as it left is still drawn', () async {
    final rig = Rig(frame: const Duration(seconds: 5));
    final done = <Line>[];
    late final TerminalProgram program;
    program = rig.program(
      draw: (screen) {
        screen.draw([...done], const []);
        done.clear();
      },
      press: (_) {
        done.add([const Span('last')]);
        program.leave();
      },
    );
    final pending = program.run();
    rig.input.add([0x61, 0x62]);
    expect(await pending, 0);
    expect('last'.allMatches(rig.out.toString()).length, 1);
  });

  test('the end of the input waits for the start and the presses', () async {
    final rig = Rig(terminal: false);
    final done = <Line>[];
    var ready = false;
    final program = rig.program(
      draw: (screen) {
        screen.draw([...done], const []);
        done.clear();
      },
      press: (stroke) async {
        await Future<void>.delayed(const Duration(milliseconds: 20));
        if (stroke.chord == null) done.add([Span('answer to ${stroke.text}')]);
      },
    );
    final pending = program.run(
      start: () async {
        await Future<void>.delayed(const Duration(milliseconds: 40));
        ready = true;
      },
    );
    rig.input.add(utf8.encode('one\ntwo\n'));
    unawaited(rig.input.close());
    expect(await pending, 0);
    expect(ready, isTrue);
    expect(rig.out.toString(), 'answer to one\nanswer to two\n');
  });

  test('a resize paints at once', () async {
    final rig = Rig();
    final sizes = <int>[];
    final program = rig.program(
      draw: (screen) {
        sizes.add(screen.size.columns);
        screen.draw(const [], const []);
      },
    );
    final pending = program.run();
    await until(() => sizes.isNotEmpty);
    rig.columns = 40;
    rig.resized.add(null);
    await until(() => sizes.last == 40);
    final paints = sizes.length;
    rig.resized.add(null);
    await Future<void>.delayed(Duration.zero);
    expect(sizes.length, paints);
    program.leave();
    expect(await pending, 0);
  });

  test('plain mode reads lines and writes no sequence', () async {
    final rig = Rig(terminal: false);
    final program = rig.program(
      draw: (screen) => screen.draw([
        [const Span('kept')],
      ], const []),
    );
    final pending = program.run();
    expect(rig.out.toString(), 'kept\n');
    expect(rig.out.toString(), isNot(contains('\x1b')));
    expect(rig.order, isNot(contains('raw')));
    rig.input.add(utf8.encode('hi\nthere\n'));
    await until(() => rig.seen.length >= 4);
    expect(rig.seen, [
      const Stroke.typed('hi'),
      const Stroke.chord(Chord('Enter')),
      const Stroke.typed('there'),
      const Stroke.chord(Chord('Enter')),
    ]);
    rig.sigint.add(null);
    await until(() => rig.seen.length == 5);
    expect(rig.seen.last, const Stroke.chord(Chord('C', control: true)));
    program.leave();
    expect(await pending, 0);
    expect(rig.restores, 0);
  });

  test('a dumb terminal is plain, and no colour drops only colour', () async {
    final dumb = Rig(term: 'dumb');
    final plain = dumb.program(
      draw: (screen) => screen.draw([
        [const Span('text', Style.code)],
      ], const []),
    );
    final left = plain.run();
    expect(dumb.out.toString(), 'text\n');
    plain.leave();
    expect(await left, 0);
    expect(dumb.order, isNot(contains('raw')));

    final faded = Rig(noColor: true);
    final colored = faded.program(
      draw: (screen) => screen.draw([
        [const Span('text', Style.code)],
      ], const []),
    );
    final right = colored.run();
    expect(faded.out.toString(), contains('text'));
    expect(faded.out.toString(), contains('\x1b['));
    expect(faded.out.toString(), isNot(contains(RegExp(r'\x1b\[\d+m'))));
    colored.leave();
    expect(await right, 0);
    expect(faded.order, contains('raw'));
  });

  test('plain asked for is plain on a terminal too', () async {
    final rig = Rig();
    final program = rig.program(
      plain: true,
      draw: (screen) => screen.draw([
        [const Span('line')],
      ], const []),
    );
    final pending = program.run();
    expect(rig.out.toString(), 'line\n');
    program.leave();
    expect(await pending, 0);
    expect(rig.order, isNot(contains('raw')));
  });
}
