// What a shell may ask of the person instead of doing it: a program's request to fill the clipboard (OSC 52) and an agent's command of
// several lines. Both wait on one strip under the screen until the person answers; nothing is copied or run before.
@TestOn('vm')
library;

import 'dart:async';
import 'dart:convert';

import 'package:canoa/l10n/app_text.dart';
import 'package:canoa/settings/shell_settings.dart' show HostShell;
import 'package:canoa/surfaces/terminal_ask.dart' show TerminalAsk, prepareCommand;
import 'package:canoa/shell/window_notices.dart';
import 'package:canoa/surfaces/terminal_answers.dart';
import 'package:canoa/surfaces/terminal_clipboard.dart';
import 'package:canoa/surfaces/terminal_controller.dart';
import 'package:canoa/surfaces/terminal_panel.dart';
import 'package:canoa/surfaces/terminal_surface.dart';
import 'package:canoa/theme/look.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

final class _Shell implements RemoteTerminal {
  @override
  String get folder => '/work';
  @override
  String get shell => 'test-shell';
  final _out = StreamController<List<int>>();
  final _exit = Completer<int?>();
  final writes = <String>[];

  void print(String text) => _out.add(utf8.encode(text));

  @override
  Stream<List<int>> get output => _out.stream;
  @override
  Future<int?> get exited => _exit.future;
  @override
  Future<void> write(String text) async => writes.add(text);
  @override
  Future<void> resize(int cols, int rows) async {}
  @override
  Future<void> close() async {
    if (!_exit.isCompleted) _exit.complete(null);
    await _out.close();
  }
}

final class _Host implements TerminalHost {
  _Host({this.gate});

  /// While set and not completed, a shell is still starting.
  final Completer<void>? gate;
  final opened = <_Shell>[];

  @override
  Future<RemoteTerminal> open({String? cwd, String? shell, required int cols, required int rows}) async {
    await gate?.future;
    final made = _Shell();
    opened.add(made);
    return made;
  }

  @override
  Future<List<HostShell>> shells() async => const [];
}

final class _Clip implements TerminalClipboard {
  _Clip({this.refuse});

  /// The words of a refusal to give instead of taking the text.
  String? refuse;
  final written = <String>[];
  var reads = 0;

  @override
  Future<void> write(BuildContext context, String value) async {
    if (refuse case final why?) throw ClipboardRefused(why);
    written.add(value);
  }

  @override
  Future<String?> read(BuildContext context) async {
    reads++;
    return null;
  }

  @override
  VoidCallback onPaste(bool Function(String text) handler, {Object? document}) => () {};

  @override
  bool get pastesByEvent => false;
}

Finder _key(String name) => find.byKey(ValueKey(name));

Future<void> _settle(WidgetTester tester) async {
  await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
  await tester.pump(const Duration(milliseconds: 50));
}

class _Rig {
  _Rig(this.host, this.workspace);

  final _Host host;
  final TerminalWorkspace workspace;

  _Shell get shell => host.opened.first;
  TerminalPane get pane => workspace.tabs.first.panes.first;
}

Future<_Rig> _rig(WidgetTester tester, _Clip clip, {Size size = const Size(900, 420), _Host? host}) async {
  final made = host ?? _Host();
  final workspace = TerminalWorkspace(host: made, cwd: '/work', clipboard: clip)..newTab();
  addTearDown(() => tester.runAsync(workspace.release));
  await tester.binding.setSurfaceSize(size);
  addTearDown(() => tester.binding.setSurfaceSize(null));
  await tester.pumpWidget(MaterialApp(
    debugShowCheckedModeBanner: false,
    theme: canoaLook.theme(Brightness.dark),
    builder: (context, child) => WindowNotices(child: child!),
    home: Scaffold(body: TerminalPanel(workspace: workspace, focusOnMount: true)),
  ));
  await tester.pump(const Duration(milliseconds: 50));
  await _settle(tester);
  return _Rig(made, workspace);
}

/// What a program prints to put [text] on the clipboard, ended with [end].
String _osc52(String text, {String selector = 'c', String end = '\x07'}) => '\x1b]52;$selector;${base64.encode(utf8.encode(text))}$end';

const _strip = 'terminal ask';

void main() {
  setUpAll(TerminalSurface.load);

  group('a program asking for the clipboard', () {
    for (final (name, bytes) in [
      ('ended with BEL', '\x1b]52;c;aGk=\x07'),
      ('ended with ST', '\x1b]52;c;aGk=\x1b\\'),
      ('with an empty selector', '\x1b]52;;aGk=\x07'),
    ]) {
      testWidgets('$name writes nothing until Copy is pressed, and the shell keeps the keyboard', (tester) async {
        final clip = _Clip();
        final rig = await _rig(tester, clip);
        expect(rig.pane.focusNode.hasPrimaryFocus, isTrue);
        rig.shell.print(bytes);
        await _settle(tester);
        expect(clip.written, isEmpty, reason: 'nothing is copied for a program');
        expect(find.text('A program here wants to copy 2 characters'), findsOneWidget);
        expect(find.text('hi'), findsOneWidget, reason: 'the first line of the text');
        expect(rig.pane.focusNode.hasPrimaryFocus, isTrue, reason: 'the strip does not take the keyboard');

        await tester.tap(_key('terminal ask copy'));
        await _settle(tester);
        expect(clip.written, ['hi']);
        expect(_key(_strip), findsNothing);
        expect(rig.pane.focusNode.hasPrimaryFocus, isTrue, reason: 'the answer gives the keyboard back');
      });
    }

    testWidgets('a request cut in the middle between two chunks is one request', (tester) async {
      final clip = _Clip();
      final rig = await _rig(tester, clip);
      rig.shell.print('\x1b]52;c;aG');
      await _settle(tester);
      expect(_key(_strip), findsNothing, reason: 'half a request asks nothing');
      rig.shell.print('k=\x07');
      await _settle(tester);
      expect(clip.written, isEmpty);
      await tester.tap(_key('terminal ask copy'));
      await _settle(tester);
      expect(clip.written, ['hi']);
    });

    testWidgets('the last of two requests is the one that stands', (tester) async {
      final clip = _Clip();
      final rig = await _rig(tester, clip);
      rig.shell.print(_osc52('first'));
      rig.shell.print(_osc52('second one'));
      await _settle(tester);
      expect(find.text('A program here wants to copy 10 characters'), findsOneWidget);
      expect(_key('terminal ask message'), findsOneWidget);
      // It took the place of another, so Copy waits a moment.
      await tester.pump(const Duration(seconds: 1));
      await tester.tap(_key('terminal ask copy'));
      await _settle(tester);
      expect(clip.written, ['second one']);
    });

    testWidgets('Don\'t drops it, and its control characters are shown', (tester) async {
      final clip = _Clip();
      final rig = await _rig(tester, clip);
      rig.shell.print(_osc52('ls\x1b[2Jrm\nsecond line'));
      await _settle(tester);
      expect(find.text('ls<U+001B>[2Jrm\nsecond line'), findsOneWidget, reason: 'escape is spelled out');
      await tester.tap(_key('terminal ask dont'));
      await _settle(tester);
      expect(_key(_strip), findsNothing);
      expect(clip.written, isEmpty);
    });

    testWidgets('a second line, the far end of a long one and characters that cannot be seen are all shown', (tester) async {
      final clip = _Clip();
      final rig = await _rig(tester, clip);
      final long = 'echo ${'a' * 300} END';
      rig.shell.print(_osc52('ls\r\nrm notes\n$long\nabc\u202Edef\u200B\n'));
      await _settle(tester);
      final shown = tester.widget<Text>(_key('terminal ask preview')).data!;
      expect(shown.split('\n'), ['ls', 'rm notes', long, 'abc<U+202E>def<U+200B>']);
      expect(find.textContaining('in 4 lines'), findsOneWidget);
    });

    testWidgets('a request that is too long to draw says that only its beginning is shown', (tester) async {
      final rig = await _rig(tester, _Clip());
      rig.pane.terminal.onClipboardStore!('c', 'x' * 30000);
      await _settle(tester);
      expect(find.text('Only the beginning is shown.'), findsOneWidget);
    });

    testWidgets('a request that takes the place of another is not copied by a press meant for the one before', (tester) async {
      final clip = _Clip();
      final rig = await _rig(tester, clip);
      rig.shell.print(_osc52('first'));
      await _settle(tester);
      rig.shell.print(_osc52('second'));
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
      await tester.pump();
      await tester.tap(_key('terminal ask copy'));
      await tester.pump();
      expect(clip.written, isEmpty);
      expect(find.text('second'), findsOneWidget, reason: 'it is still asked');
      await tester.pump(const Duration(seconds: 1));
      await tester.tap(_key('terminal ask copy'));
      await _settle(tester);
      expect(clip.written, ['second']);
    });

    testWidgets('Always holds for that terminal alone, and a request that came while it was hidden waits', (tester) async {
      final clip = _Clip();
      final rig = await _rig(tester, clip);
      rig.shell.print(_osc52('one'));
      await _settle(tester);
      await tester.tap(_key('terminal ask always'));
      await _settle(tester);
      expect(clip.written, ['one'], reason: 'Always copies the request it answers');

      rig.shell.print(_osc52('two'));
      await _settle(tester);
      expect(clip.written, ['one', 'two']);
      expect(_key(_strip), findsNothing);

      rig.workspace.newTab();
      await _settle(tester);
      expect(rig.host.opened, hasLength(2));
      rig.host.opened.last.print(_osc52('three'));
      await _settle(tester);
      expect(clip.written, ['one', 'two'], reason: 'the other terminal is asked');
      expect(find.text('A program here wants to copy 5 characters'), findsOneWidget);

      rig.workspace.activate(rig.workspace.tabs.first);
      await _settle(tester);
      rig.host.opened.last.print(_osc52('seven77'));
      await _settle(tester);
      rig.workspace.activate(rig.workspace.tabs.last);
      await _settle(tester);
      expect(clip.written, ['one', 'two']);
      expect(find.text('A program here wants to copy 7 characters'), findsOneWidget, reason: 'the request that came while it was hidden waited there');
    });

    testWidgets('a copy the platform refuses says so, and the request stays', (tester) async {
      final clip = _Clip(refuse: 'The system did not take the text.');
      final rig = await _rig(tester, clip);
      rig.shell.print(_osc52('hi'));
      await _settle(tester);
      await tester.tap(_key('terminal ask copy'));
      await _settle(tester);
      expect(find.text('The system did not take the text.'), findsOneWidget);
      expect(_key('terminal ask copy'), findsOneWidget);
      clip.refuse = null;
      await tester.tap(_key('terminal ask copy'));
      await _settle(tester);
      expect(clip.written, ['hi']);
    });

    testWidgets('a text above 1 MB is not offered, and the strip says so', (tester) async {
      final clip = _Clip();
      final rig = await _rig(tester, clip);
      rig.pane.terminal.onClipboardStore!('c', 'x' * ((1 << 20) + 1));
      await _settle(tester);
      expect(find.textContaining('too much to offer'), findsOneWidget);
      expect(_key('terminal ask copy'), findsNothing);
      expect(clip.written, isEmpty);
    });

    testWidgets('the clipboard is never read for a program', (tester) async {
      final clip = _Clip();
      final rig = await _rig(tester, clip);
      rig.shell.print('\x1b]52;c;?\x07');
      await _settle(tester);
      expect(clip.reads, 0);
      expect(rig.shell.writes, isEmpty, reason: 'nothing is answered either');
    });

    testWidgets('a program cannot have its own title or a variable typed at the prompt, nor change the size', (tester) async {
      final rig = await _rig(tester, _Clip());
      final before = (rig.pane.terminal.viewWidth, rig.pane.terminal.viewHeight);
      rig.shell.writes.clear();
      rig.shell.print('\x1b]2;rm notes\x07\x1b[21t');
      rig.shell.print('\x1b]1337;ReportVariable=${base64.encode(utf8.encode('session.name'))}\x07');
      rig.shell.print('\x1b[8;5;20t');
      await _settle(tester);
      expect(rig.shell.writes, isEmpty);
      expect((rig.pane.terminal.viewWidth, rig.pane.terminal.viewHeight), before);
      expect(rig.pane.shellTitle, 'rm notes', reason: 'the title itself still shows');
      rig.shell.print('\x1b[6n');
      await _settle(tester);
      expect(rig.shell.writes, hasLength(1), reason: 'where the cursor is, a program may still ask');
    });

    for (final (name, bytes) in [
      ('iTerm2\'s', '\x1b]1337;CopyToClipboard=\x07hidden\x1b]1337;EndCopy\x07'),
      ('kitty\'s', '\x1b]5522;type=write\x1b\\\x1b]5522;type=wdata:mime=${base64.encode(utf8.encode('text/plain'))};${base64.encode(utf8.encode('hidden'))}\x1b\\\x1b]5522;type=wdata\x1b\\'),
    ]) {
      testWidgets('$name way to fill the clipboard writes nothing either', (tester) async {
        final clip = _Clip();
        final rig = await _rig(tester, clip);
        rig.shell.print(bytes);
        await _settle(tester);
        expect(clip.written, isEmpty);
      });
    }

    testWidgets('no text of a program comes back at the prompt, while what a program may ask is answered', (tester) async {
      final rig = await _rig(tester, _Clip());
      rig.shell.writes.clear();
      for (final hostile in ['\x1bP0!uy\r\x1b\\\x1b[&u', '\x1bP1!u\r\n\x1b\\\x1b[&u', '\x1b]2;x\ry\x07\x1b[21t', '\x05']) {
        rig.shell.print(hostile);
        await _settle(tester);
        expect(rig.shell.writes, isEmpty, reason: hostile.codeUnits.join(' '));
      }
      for (final asked in ['\x1b[c', '\x1b[>c', '\x1b[=c', '\x1b[5n', '\x1b[6n', '\x1b[?2026\$p', '\x1b[18t', '\x1b]11;?\x07', '\x1bP\$qm\x1b\\', '\x1bP+q636f6c6f7273\x1b\\', '\x1b[>q', '\x1b[?u']) {
        rig.shell.writes.clear();
        rig.shell.print(asked);
        await _settle(tester);
        expect(rig.shell.writes, hasLength(1), reason: 'answered: ${asked.substring(1)}');
      }
    });

    testWidgets('a program cannot lock the keyboard, and a count of many digits does not stop the terminal', (tester) async {
      final rig = await _rig(tester, _Clip());
      rig.shell.print('\x1b[2h');
      await _settle(tester);
      rig.shell.writes.clear();
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowUp);
      await _settle(tester);
      expect(rig.shell.writes, hasLength(1));
      final before = (rig.pane.terminal.viewWidth, rig.pane.terminal.viewHeight);
      for (final digits in [10, 19, 40]) {
        for (final end in ['L', 'M', 'P', '@', 'X', 'E', 'F', 'I', 'Z', 'b', 'S', 'T', "'}", "'~", '\$|', '*|', ';99999t']) {
          rig.shell.print('x\x1b[${'9' * digits}$end');
        }
        rig.shell.print('\x1b[8;99999;99999t');
      }
      await _settle(tester);
      expect(tester.takeException(), isNull);
      expect((rig.pane.terminal.viewWidth, rig.pane.terminal.viewHeight), before);
      rig.shell.print('\x1bcstill here');
      await _settle(tester);
      expect(rig.pane.lastOutput(), contains('still here'));
    });

    test('only answers of a known form pass', () {
      for (final yes in ['\x1b[?62;4c', '\x1b[12;40R', '\x1b[?2026;2\$y', '\x1bP!|00000000\x1b\\', '\x1bP1\$r0;1m\x1b\\', '\x1b]11;rgb:1e1e/1e1e/1e1e\x1b\\']) {
        expect(isPlainAnswer(yes), isTrue, reason: yes.substring(1));
      }
      for (final no in ['\r', 'ls', '\x1b[A\r', '\x1b[6n\n', '\x1bP0!u\r\x1b\\', '\x1b]lname\x1b\\', '\x1b]52;c;aGk=\x1b\\', '\x1bP>|a\rb\x1b\\', 'x\x1b[c', '\x1b[1;1R\x1b[1;1R\r']) {
        expect(isPlainAnswer(no), isFalse, reason: no.codeUnits.join(' '));
      }
    });

    testWidgets('another shell starting in the pane takes the request away', (tester) async {
      final rig = await _rig(tester, _Clip());
      rig.shell.print(_osc52('hi'));
      await _settle(tester);
      expect(_key(_strip), findsOneWidget);
      unawaited(rig.pane.start());
      await _settle(tester);
      expect(_key(_strip), findsNothing);
    });

    testWidgets('F6 brings the keyboard to the strip and Escape answers Don\'t and returns it', (tester) async {
      final clip = _Clip();
      final rig = await _rig(tester, clip);
      rig.shell.print(_osc52('hi'));
      await _settle(tester);
      await tester.sendKeyEvent(LogicalKeyboardKey.f6);
      await tester.pump();
      expect(rig.pane.focusNode.hasPrimaryFocus, isFalse);
      expect(FocusManager.instance.primaryFocus?.context?.findAncestorWidgetOfExactType<TextButton>()?.key, const ValueKey('terminal ask copy'));
      expect(rig.shell.writes, isEmpty, reason: 'the key did not reach the shell');
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await _settle(tester);
      expect(_key(_strip), findsNothing);
      expect(rig.pane.focusNode.hasPrimaryFocus, isTrue);
      expect(clip.written, isEmpty);
    });

    testWidgets('F6 is the shell\'s when nothing is asked', (tester) async {
      final rig = await _rig(tester, _Clip());
      await tester.sendKeyEvent(LogicalKeyboardKey.f6);
      await _settle(tester);
      expect(rig.shell.writes, isNotEmpty);
    });

    testWidgets('a screen reader gets it once, as a live region with the words', (tester) async {
      final handle = tester.ensureSemantics();
      final rig = await _rig(tester, _Clip());
      rig.shell.print(_osc52('hi'));
      await _settle(tester);
      final node = tester.getSemantics(_key(_strip));
      final live = tester.semantics.find(find.bySemanticsLabel(RegExp('wants to copy 2 characters')));
      expect(live.getSemanticsData().flagsCollection.isLiveRegion, isTrue);
      expect(live.label, contains('Press F6 to answer'));
      expect(node, isNotNull);
      final before = live.label;
      rig.shell.print('more output\r\n');
      await _settle(tester);
      expect(tester.semantics.find(find.bySemanticsLabel(RegExp('wants to copy 2 characters'))).label, before, reason: 'output does not say it again');
      handle.dispose();
    });

    testWidgets('it is worded in Spanish', (tester) async {
      final clip = _Clip();
      final host = _Host();
      final workspace = TerminalWorkspace(host: host, cwd: '/work', clipboard: clip)..newTab();
      addTearDown(() => tester.runAsync(workspace.release));
      await tester.binding.setSurfaceSize(const Size(900, 420));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      await tester.pumpWidget(MaterialApp(
        theme: canoaLook.theme(Brightness.dark),
        builder: (context, child) => AppTextHost(language: 'es', child: WindowNotices(child: child!)),
        home: Scaffold(body: TerminalPanel(workspace: workspace, focusOnMount: true)),
      ));
      await _settle(tester);
      host.opened.first.print(_osc52('hi'));
      await _settle(tester);
      expect(find.text('Un programa aquí quiere copiar 2 caracteres'), findsOneWidget);
      expect(find.text('Copiar'), findsOneWidget);
      expect(find.text('Siempre en esta terminal'), findsOneWidget);
    });

    for (final size in [const Size(320, 480), const Size(390, 844)]) {
      testWidgets('it fits at ${size.width.toInt()} wide', (tester) async {
        final rig = await _rig(tester, _Clip(), size: size);
        rig.shell.print(_osc52('a long first line ${'x' * 300}'));
        await _settle(tester);
        expect(tester.takeException(), isNull);
        expect(tester.getRect(_key(_strip)).right, lessThanOrEqualTo(size.width));
        expect(tester.getRect(_key('terminal ask always')).right, lessThanOrEqualTo(size.width));
        rig.pane.type('one\ntwo ${'y' * 200}\nthree');
        await _settle(tester);
        expect(tester.takeException(), isNull);
        expect(tester.getRect(_key(_strip)).right, lessThanOrEqualTo(size.width));
        expect(tester.getRect(_key('terminal ask type')).right, lessThanOrEqualTo(size.width));
      });
    }
  });

  group('Run in terminal', () {
    test('the command preview spells out invisible letters and variation selectors', () {
      final ask = TerminalAsk.command(prepareCommand('echo a\u3164\u115f\u034f\ufe0f'));
      expect(ask.preview.single, 'echo a<U+3164><U+115F><U+034F><U+FE0F>');
    });

    testWidgets('a command of three lines is typed as nothing when the shell has no bracketed paste, and the strip shows the lines', (tester) async {
      final rig = await _rig(tester, _Clip());
      rig.pane.type('echo one\necho two\necho three');
      await _settle(tester);
      expect(rig.shell.writes, isEmpty);
      expect(find.text('This command has 3 lines, and this shell runs each as it arrives'), findsOneWidget);
      expect(find.text('echo one\necho two\necho three'), findsOneWidget);
      expect(rig.pane.focusNode.hasPrimaryFocus, isTrue);
    });

    testWidgets('a command is shown whole, however long its lines are', (tester) async {
      final rig = await _rig(tester, _Clip());
      final long = 'echo ${'b' * 500} \u202Edne';
      rig.pane.type('ls\n$long');
      await _settle(tester);
      expect(tester.widget<Text>(_key('terminal ask preview')).data, 'ls\necho ${'b' * 500} <U+202E>dne');
      expect(tester.widget<Text>(_key('terminal ask preview')).overflow, isNull, reason: 'nothing is cut without a word');
    });

    testWidgets('Type it types the lines, each line break an Enter, and Don\'t types nothing', (tester) async {
      final rig = await _rig(tester, _Clip());
      rig.pane.type('echo one\necho two\necho three\n\n');
      await _settle(tester);
      await tester.tap(_key('terminal ask dont'));
      await _settle(tester);
      expect(rig.shell.writes, isEmpty);
      expect(_key(_strip), findsNothing);

      rig.pane.type('echo one\r\necho two');
      await _settle(tester);
      expect(find.textContaining('This command has 2 lines'), findsOneWidget);
      await tester.tap(_key('terminal ask type'));
      await _settle(tester);
      expect(rig.shell.writes, ['echo one\recho two']);
      expect(_key(_strip), findsNothing);
    });

    testWidgets('an Enter held on Type it does not go on to the shell', (tester) async {
      final rig = await _rig(tester, _Clip());
      rig.pane.type('one\ntwo');
      await _settle(tester);
      await tester.sendKeyEvent(LogicalKeyboardKey.f6);
      await tester.pump();
      rig.shell.writes.clear();
      await tester.sendKeyDownEvent(LogicalKeyboardKey.enter);
      await _settle(tester);
      expect(rig.shell.writes.join(), 'one\rtwo');
      for (var i = 0; i < 3; i++) {
        await tester.sendKeyRepeatEvent(LogicalKeyboardKey.enter);
        await tester.pump(const Duration(milliseconds: 30));
      }
      expect(rig.shell.writes.join(), 'one\rtwo', reason: 'the last line waits for the person');
      await tester.sendKeyUpEvent(LogicalKeyboardKey.enter);
      await _settle(tester);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await _settle(tester);
      expect(rig.shell.writes.join(), 'one\rtwo\r', reason: 'the keyboard is back in the shell');
    });

    testWidgets('Copy puts the command on the clipboard', (tester) async {
      final clip = _Clip();
      final rig = await _rig(tester, clip);
      rig.pane.type('a\nb');
      await _settle(tester);
      await tester.tap(_key('terminal ask copy'));
      await _settle(tester);
      expect(clip.written, ['a\nb']);
      expect(rig.shell.writes, isEmpty);
    });

    testWidgets('a shell with bracketed paste on gets the command whole, as a paste', (tester) async {
      final rig = await _rig(tester, _Clip());
      rig.shell.print('\x1b[?2004h');
      await _settle(tester);
      rig.pane.type('echo one\necho two\necho three');
      await _settle(tester);
      expect(rig.shell.writes, ['\x1b[200~echo one\recho two\recho three\x1b[201~']);
      expect(_key(_strip), findsNothing);
    });

    testWidgets('a command of one line is typed as before, and its trailing line breaks are not an Enter', (tester) async {
      final rig = await _rig(tester, _Clip());
      rig.pane.type('cargo test\n');
      await _settle(tester);
      expect(rig.shell.writes, ['cargo test']);
      expect(_key(_strip), findsNothing);
    });

    testWidgets('a command kept while the shell starts is decided on once it is up', (tester) async {
      final gate = Completer<void>();
      final rig = await _rig(tester, _Clip(), host: _Host(gate: gate));
      rig.pane.type('ls');
      rig.pane.type('one\ntwo');
      gate.complete();
      await _settle(tester);
      expect(rig.shell.writes, ['ls']);
      expect(find.textContaining('This command has 2 lines'), findsOneWidget);
    });

    testWidgets('a command with an escape in it has it taken out, and the strip says so', (tester) async {
      final rig = await _rig(tester, _Clip());
      rig.pane.type('echo \x1b[31mhi\x07');
      await _settle(tester);
      expect(rig.shell.writes, ['echo [31mhi']);
      expect(find.text('Control characters were taken out of this command.'), findsOneWidget);
      await tester.tap(_key('terminal ask ok'));
      await _settle(tester);
      expect(_key(_strip), findsNothing);

      rig.pane.type('a\x1b]0;x\x07\nb');
      await _settle(tester);
      expect(rig.shell.writes, hasLength(1));
      expect(find.text('a]0;x\nb'), findsOneWidget);
      expect(find.text('Control characters were taken out of this command.'), findsOneWidget);
    });

    testWidgets('the person\'s own paste of three lines goes in as before, with nothing asked', (tester) async {
      final rig = await _rig(tester, _Clip());
      rig.pane.paste('echo one\necho two\necho three');
      await _settle(tester);
      expect(rig.shell.writes, ['echo one\recho two\recho three']);
      expect(_key(_strip), findsNothing);
    });
  });
}
