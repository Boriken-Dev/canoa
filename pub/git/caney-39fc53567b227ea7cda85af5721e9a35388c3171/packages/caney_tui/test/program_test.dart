import 'dart:async';
import 'dart:convert';

import 'package:caney_core/chords.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:test/test.dart';

import 'screen.dart';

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
      onPause: () => order.add('pause'),
      onResume: () => order.add('resume'),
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
    FutureOr<void> Function()? inputEnded,
    List<Line> Function(Object? error)? farewell,
    bool plain = false,
  }) => TerminalProgram.drive(
    drive,
    plain: plain,
    inputEnded: inputEnded,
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

  for (final plain in [true, false]) {
    test('a question nobody can answer is refused, plain=$plain', () async {
      final rig = Rig();
      final answer = Completer<void>();
      final said = <String>[];
      late final TerminalProgram program;
      program = rig.program(
        plain: plain,
        press: (stroke) {
          said.add(stroke.chord?.key ?? stroke.text);
          return answer.future;
        },
        inputEnded: () {
          said.add('ended');
          program.leave(2);
          answer.complete();
        },
      );
      final pending = program.run();
      rig.input.add(utf8.encode(plain ? 'hi\n' : 'h'));
      unawaited(rig.input.close());
      expect(await pending, 2);
      expect(said, [
        if (plain) ...['hi', 'Enter'] else 'h',
        'ended',
      ]);
    });
  }

  test('the run waits for inputEnded, and then leaves with 0', () async {
    final rig = Rig();
    var ends = 0;
    final work = Completer<void>();
    final pending = rig
        .program(
          inputEnded: () {
            ends++;
            return work.future;
          },
        )
        .run();
    var done = false;
    unawaited(pending.then((_) => done = true));
    await rig.input.close();
    await until(() => ends == 1);
    await until(() => done);
    expect(done, isFalse);
    work.complete();
    expect(await pending, 0);
    expect(ends, 1);
  });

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

  group('suspend', () {
    late Rig rig;
    late List<Line> done;
    late Future<void> Function() work;
    late TerminalProgram program;
    Object? thrown;

    setUp(() {
      rig = Rig();
      done = [];
      thrown = null;
      program = rig.program(
        draw: (screen) {
          screen.draw(
            [...done],
            [
              [Span('draft ${screen.size.columns}')],
            ],
          );
          done.clear();
        },
        press: (stroke) async {
          rig.seen.add(stroke);
          if (stroke.text != 'e') return;
          try {
            await program.suspend(work);
          } catch (error) {
            thrown = error;
          }
        },
      );
    });

    test('gives the terminal away and takes it back', () async {
      final finish = Completer<void>();
      var given = '';
      work = () {
        rig.order.add('work');
        given = rig.out.toString();
        return finish.future;
      };
      final pending = program.run();
      await until(() => rig.out.isNotEmpty);
      rig.input.add([0x65, 0x78]);
      await until(() => rig.order.contains('work'));
      expect(rig.order, ['raw', 'pause', 'restore', 'work']);
      final screen = Screen((columns: 20, rows: 6))..write(given);
      expect(screen.lines.join(), isEmpty);
      expect(
        (screen.visible, screen.paste, screen.focus),
        (true, false, false),
      );

      // Nothing is written or pressed meanwhile, and the size is read again after it.
      done.add([const Span('kept')]);
      program.redraw();
      rig.sigint.add(null);
      rig.columns = 30;
      rig.resized.add(null);
      expect(program.bell(), isFalse);
      await Future<void>.delayed(const Duration(milliseconds: 20));
      expect(rig.out.toString(), given);
      expect(rig.seen, [const Stroke.typed('e')]);

      rig.out.clear();
      finish.complete();
      await until(() => rig.seen.length > 1);
      expect(rig.order.skip(4), ['restore', 'raw', 'resume']);
      expect(rig.seen.last, const Stroke.typed('x'));
      final back = Screen((columns: 30, rows: 6))..write(rig.out.toString());
      expect(back.lines, ['kept', 'draft 30']);
      expect((back.visible, back.paste, back.focus), (false, true, true));
      program.leave(3);
      expect(await pending, 3);
    });

    test('takes it back when the work throws', () async {
      work = () => throw StateError('no such program');
      final pending = program.run();
      rig.input.add([0x65]);
      await until(() => rig.order.contains('resume'));
      expect('$thrown', contains('no such program'));
      rig.input.add([0x79]);
      await until(() => rig.seen.length > 1);
      expect(rig.seen.last, const Stroke.typed('y'));
      program.leave();
      expect(await pending, 0);
    });

    test('a leave waits for the work, a stop signal does not', () async {
      for (final signal in [false, true]) {
        rig = Rig();
        final finish = Completer<void>();
        work = () {
          rig.order.add('work');
          return finish.future;
        };
        final own = rig;
        late final TerminalProgram given;
        given = own.program(
          press: (_) => given.suspend(work),
          farewell: (_) => [
            [const Span('bye')],
          ],
        );
        var ended = false;
        final pending = given.run()..then((_) => ended = true).ignore();
        own.input.add([0x65]);
        await until(() => own.order.contains('work'));
        final before = own.out.toString();
        signal ? own.sigterm.add(null) : given.leave(4);
        await Future<void>.delayed(const Duration(milliseconds: 20));
        expect(ended, signal);
        expect(own.out.toString(), before);
        expect(own.restores, 1);
        finish.complete();
        expect(await pending, signal ? 0 : 4);
        await until(() => false);
        expect(own.out.toString().contains('bye'), !signal);
        expect(own.order.where((step) => step == 'raw').length, 1);
      }
    });

    test('once at a time, and only while running', () async {
      work = () => program.suspend(() {});
      await expectLater(program.suspend(() {}), throwsStateError);
      final pending = program.run();
      rig.input.add([0x65]);
      await until(() => thrown != null);
      expect('$thrown', contains('given away already'));
      program.leave();
      expect(await pending, 0);
    });
  });

  test('a bell and a command are written whole, and plain has none', () async {
    final rig = Rig();
    final program = rig.program();
    expect(program.bell(), isFalse);
    final pending = program.run();
    await until(() => rig.input.hasListener);
    rig.out.clear();
    expect(program.bell(), isTrue);
    expect(program.osc('9;a\x07b\x1b]2;no\x07\x1b\\c\u009c\nd'), isTrue);
    expect(rig.out.toString(), '\x07\x1b]9;abc d\x07');
    program.leave();
    expect(await pending, 0);

    final flat = Rig(terminal: false);
    final plain = flat.program();
    final other = plain.run();
    expect(plain.osc('9;a'), isFalse);
    expect(flat.out.toString(), isEmpty);
    plain.leave();
    expect(await other, 0);
  });

  test('a plain program gives its input away too', () async {
    final rig = Rig(terminal: false);
    late final TerminalProgram program;
    program = rig.program(
      press: (stroke) async {
        rig.seen.add(stroke);
        if (stroke.text == 'edit') {
          await program.suspend(() => rig.order.add('work'));
        }
      },
    );
    final pending = program.run();
    rig.input.add(utf8.encode('edit\n'));
    await until(() => rig.order.contains('resume'));
    expect(rig.order, ['pause', 'work', 'resume']);
    rig.input.add(utf8.encode('next\n'));
    await until(() => rig.seen.contains(const Stroke.typed('next')));
    expect(rig.seen, contains(const Stroke.typed('next')));
    expect(rig.out.toString(), isNot(contains('\x1b')));
    program.leave();
    expect(await pending, 0);
  });
}
