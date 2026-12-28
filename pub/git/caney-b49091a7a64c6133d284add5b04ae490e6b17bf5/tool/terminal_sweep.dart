// Every control sequence with numbers no program sends, those with a line end in them that end late, and the strings that never end, into
// the terminal's reader: each has a second, may not throw, does a line end once, and leaves the size as it was. A sequence that takes all the memory ends this program, so it runs under a limit:
//
//   dart --old_gen_heap_size=600 tool/terminal_sweep.dart            every one, some minutes on one core
//   dart --old_gen_heap_size=600 tool/terminal_sweep.dart --small    ten seconds; test/terminal/terminal_sweep_test.dart
//
// After a new xterm2 run the whole. Prints a line for each that failed and `DONE tried N failed F`; exit code 1 when one failed.
// `--from N` goes on after a crash, `--slow` lists what took longest.
import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:isolate';

import 'package:caney/src/terminal/bounded_terminal.dart';

typedef _Tried = ({int number, int micros, String? wrong});

const _most = Duration(seconds: 1);

/// The text [each] and how often it comes in a row: strings that never end are too long to be sent about. Or a text with controls in it
/// before its last character, which with 0 times comes much later than the rest.
typedef _Case = (String each, int times);

/// How often something is written after a sequence that is not ended.
const _later = 300;

Iterable<_Case> _cases({required bool small}) sync* {
  const long = '9999999999999999999';
  final counts = small
      ? ['99999', long]
      : ['', '0', '99999', '9999999999', long, '9' * 40];
  final kinds = [
    '',
    '?',
    '>',
    if (!small) ...['=', '<'],
  ];
  // Counts larger than a screen.
  for (final end in ['\$|', '*|', 'b', 'S', 'T', ';9999999999t', "'}", "'~"]) {
    yield ('a\x1b[9999999999$end', 1);
  }
  // Not ended for long, with a line end and a bell in them.
  for (final open in ['\x1b[', '\x9b']) {
    for (final kind in ['', '?', '>', '=', '<']) {
      for (final mark in ['', '!', '\$', ' ', "'"]) {
        for (var last = 0x40; last < 0x7f; last += small ? 7 : 1) {
          yield ('$open$kind\n3\x07$mark${String.fromCharCode(last)}', 0);
        }
      }
    }
  }
  for (var mark = 0x20; mark < 0x7f; mark++) {
    for (final last in small ? ['0'] : ['0', '8', 'B', 'G', '\x07']) {
      yield ('\x1b${String.fromCharCode(mark)}\n\x07$last', 0);
    }
  }
  for (final open in ['\x90', '\x98', '\x9d', '\x9e', '\x9f']) {
    yield ('${open}1;\n\x07x\x9c', 0);
  }
  for (final open in [']0;', ']8;;', ']52;c;', 'Pq', 'P+q', 'P\$q', '_G']) {
    yield ('\x1b$open\n1\x9c', 0);
  }
  for (final kind in ['3', '4', '8']) {
    yield ('\x1b[$kind;99999;99999t', 1);
  }
  final marks = [
    '',
    for (var each = 0x20; each < 0x30; each++) String.fromCharCode(each),
  ];
  for (var last = 0x40; last < 0x7f; last++) {
    final end = String.fromCharCode(last);
    for (final mark in marks) {
      for (final kind in kinds) {
        for (final count in counts) {
          yield ('\x1b[$kind$count$mark$end', 1);
          yield ('\x1b[$kind$count;$count;$count;$count;$count$mark$end', 1);
          if (small) continue;
          yield ('\x1b[${kind}1;$count$mark$end', 1);
          yield ('\x1b[${kind}8;$count;$count$mark$end', 1);
          yield ('\x1b[$kind$count:$count:$count$mark$end', 1);
        }
      }
      // Many in a row, as many as a program sends at once.
      if (!small) yield ('a\x1b[99999$mark$end', 1000);
    }
  }
  for (var mark = 0x20; mark < 0x7f; mark++) {
    if (!small || mark < 0x30) {
      for (var last = 0x30; last < 0x7f; last++) {
        yield ('\x1b${String.fromCharCodes([mark, last])}', 1);
      }
    }
    if (!small) yield ('\x1b${String.fromCharCode(mark)}', 5000);
  }
  const texts = [
    '',
    '?',
    '$long;$long;$long;$long',
    '99999;?;99999;?',
    'c;AAAA',
    '[1;2]rgb:ffff/ffff/ffff',
    'i=$long:u=1;file://x/$long',
    'File=size=$long;width=$long;height=$long:AAAA',
    '#0;2;1;1;1!$long~-!$long~',
    'G a=T,f=32,s=99999,v=99999,i=$long,m=1;AAAA',
  ];
  final numbers = [
    for (var each = 0; each < (small ? 20 : 200); each++) '$each',
    '633',
    '666',
    '777',
    '1337',
    '5522',
    '99999',
    long,
  ];
  for (final text in texts) {
    for (final number in numbers) {
      yield ('\x1b]$number;$text\x07', 1);
    }
    for (final open in ['P', 'X', '^', '_']) {
      yield ('\x1b$open$text\x1b\\', 1);
    }
    for (final mark in ['', '!', '\$', '+', '*', '>', '=', '?']) {
      for (var last = 0x40; last < 0x7f; last++) {
        final end = String.fromCharCode(last);
        if (!small) yield ('\x1bP$long;$long$mark$end$text\x1b\\', 1);
        yield ('\x1bP99999$mark$end$text\x1b\\', 1);
      }
    }
  }
  // Never ended, some megabytes.
  final times = small ? 100 : 1000;
  for (final open in [
    '[',
    ']',
    ']52;c;',
    ']4;',
    ']8;;',
    'P',
    'Pq',
    'P+q',
    'P\$q',
    'X',
    '^',
    '_',
    '_G',
    '#',
    '(',
  ]) {
    for (final text in [
      'x',
      '9',
      ';',
      '9;',
      '\n',
      '\x1b',
      '\x1b[',
      ' ',
      '\u4f60',
    ]) {
      yield ('\x1b$open${text * 4096}', times);
    }
  }
}

/// Reads [text] as the terminal of the app does, a piece at a time; the longest one, in microseconds.
int _read(BoundedTerminal terminal, String text) {
  final watch = Stopwatch();
  var longest = 0;
  for (var from = 0; from < text.length;) {
    final to = terminal.endOfPiece(text, from);
    watch
      ..reset()
      ..start();
    terminal.write(text.substring(from, to));
    if (watch.elapsedMicroseconds > longest) {
      longest = watch.elapsedMicroseconds;
    }
    from = to;
  }
  return longest;
}

/// Counts the line ends and bells it is made to do.
class _Counting extends BoundedTerminal {
  _Counting() : super(maxLines: 1000, onCopy: _nothing);

  static void _nothing(String _) {}

  int controls = 0;

  @override
  void lineFeed() {
    controls++;
    super.lineFeed();
  }

  @override
  void bell() {
    controls++;
    super.bell();
  }
}

/// Tries each case it is sent, on a terminal of its own.
void _worker(SendPort out) {
  final cases = ReceivePort();
  out.send(cases.sendPort);
  cases.listen((each) {
    final (number, (text, times)) = each as (int, _Case);
    final _Counting terminal;
    String? wrong;
    var micros = 0;
    terminal = _Counting()..resize(120, 40, 8, 16);
    try {
      _read(terminal, 'one\r\ntwo\r\n');
      terminal.controls = 0;
      if (times == 0) {
        final last = text.length - 1;
        micros = _read(terminal, text.substring(0, last));
        for (var i = 0; i < _later; i++) {
          final took = _read(terminal, i.isEven ? '' : ';\x7f');
          if (took > micros) micros = took;
        }
        _read(terminal, text[last]);
        final most = RegExp(r'[\n\x07]').allMatches(text).length;
        if (terminal.controls > most) {
          wrong = 'did ${terminal.controls} line ends and bells for $most';
        }
        // Many short ones together, as output comes.
      } else if (text.length < 4096) {
        micros = _read(terminal, text * times);
      } else {
        for (var i = 0; i < times; i++) {
          final took = _read(terminal, i == 0 ? text : text.substring(8));
          if (took > micros) micros = took;
        }
      }
      _read(terminal, '\x18\x1b[!p\r\nafter\r\n');
      if ((terminal.viewWidth, terminal.viewHeight) != (120, 40)) {
        wrong = 'the size is ${terminal.viewWidth}x${terminal.viewHeight}';
      }
    } on Object catch (error) {
      wrong = 'threw ${'$error'.split('\n').first}';
    }
    terminal.dispose();
    out.send((number: number, micros: micros, wrong: wrong));
  });
}

final class _Bench {
  late Isolate _isolate;
  late ReceivePort _in;
  late StreamIterator<Object?> _answers;
  late SendPort _cases;

  Future<void> start() async {
    _in = ReceivePort();
    _isolate = await Isolate.spawn(_worker, _in.sendPort);
    _answers = StreamIterator(_in);
    await _answers.moveNext();
    _cases = _answers.current! as SendPort;
  }

  Future<_Tried> tryOut(int number, _Case each) async {
    _cases.send((number, each));
    // Some megabytes may take longer, each piece of them may not.
    final most = each.$2 <= 1 ? _most : _most * 10;
    final came = await _answers.moveNext().timeout(
      most,
      onTimeout: () => false,
    );
    if (came) return _answers.current! as _Tried;
    stop();
    await start();
    return (
      number: number,
      micros: most.inMicroseconds,
      wrong: 'has not ended',
    );
  }

  void stop() {
    _isolate.kill(priority: Isolate.immediate);
    _in.close();
  }
}

Future<void> main(List<String> arguments) async {
  final small = arguments.contains('--small');
  final from = switch (arguments.indexOf('--from')) {
    -1 => 0,
    final at => int.parse(arguments[at + 1]),
  };
  final bench = _Bench();
  await bench.start();
  var number = 0;
  var failed = 0;
  final slow = <(int, String)>[];
  String shown((String, int) each) {
    final text = jsonEncode(each.$1);
    return '${text.length > 90 ? '${text.substring(0, 90)}...' : text} x${each.$2}';
  }

  for (final each in _cases(small: small)) {
    number++;
    if (number < from) continue;
    if (!small && number % 5000 == 0) stderr.writeln('$number');
    final tried = await bench.tryOut(number, each);
    if (tried.wrong case final wrong?) {
      failed++;
      stdout.writeln('FAIL $number ${shown(each)} $wrong');
    }
    slow.add((tried.micros, shown(each)));
  }
  bench.stop();
  if (arguments.contains('--slow')) {
    slow.sort((a, b) => b.$1.compareTo(a.$1));
    for (final (micros, text) in slow.take(40)) {
      stdout.writeln('SLOW ${micros / 1000} ms $text');
    }
  }
  stdout.writeln(
    'DONE tried ${number - (from == 0 ? 0 : from - 1)} failed $failed',
  );
  exitCode = failed == 0 ? 0 : 1;
}
