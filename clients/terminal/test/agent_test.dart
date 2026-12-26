import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'package:canoa_terminal/chat.dart';
import 'package:test/test.dart';
import 'screen.dart';

void main() {
  for (final silent in [false, true]) {
    test('agent exit reports its reason, silent=$silent', () async {
      final binary = Platform.environment['CANOA_TEST_TUI'];
      final p = await Process.start(binary ?? Platform.resolvedExecutable, [
        if (binary == null) 'bin/canoa_tui.dart',
        Platform.resolvedExecutable,
        'test/failing_agent.dart',
        if (silent) '--silent',
      ]);
      final model = Screen((columns: 80, rows: 10));
      final output = p.stdout.transform(utf8.decoder).join();
      expect(await p.exitCode, 1);
      model.write(await output);
      expect(model.lines.join(), contains(silent ? '17' : 'first out of room'));
      expect(model.visible, isTrue);
    });
  }
  final agent = Platform.environment['CANOA_TEST_AGENT'];
  test(
    'agent EOF during startup restores the terminal',
    () async {
      final binary = Platform.environment['CANOA_TEST_TUI'];
      final p = await Process.start(binary ?? Platform.resolvedExecutable, [
        if (binary == null) 'bin/canoa_tui.dart',
        agent!,
        '--version',
      ]);
      final model = Screen((columns: 80, rows: 24));
      final output = p.stdout.transform(utf8.decoder).join();
      expect(await p.exitCode, 1);
      model.write(await output);
      expect(model.visible, isTrue);
      expect(model.paste, isFalse);
      expect(model.lines.join(), contains('ACP:'));
    },
    skip: agent == null
        ? 'Set CANOA_TEST_AGENT to the stdio_agent example'
        : false,
  );
  test(
    'program streams, asks, runs a tool, plans and stops',
    () async {
      final tmp = await Directory.current.createTemp('terminal-test-');
      addTearDown(() => tmp.delete(recursive: true));
      final binary = Platform.environment['CANOA_TEST_TUI'];
      final p = await Process.start(
        binary ?? Platform.resolvedExecutable,
        [
          if (binary == null) 'bin/canoa_tui.dart',
          agent!,
          '--scripted',
          '--state=${tmp.path}/state',
        ],
        environment: {'NO_COLOR': '1'},
      );
      addTearDown(() async {
        if (p.kill()) await p.exitCode;
      });
      final screen = Screen((columns: 80, rows: 24));
      final errors = p.stderr.transform(utf8.decoder).join();
      final frames = StreamIterator(
        p.stdout.transform(utf8.decoder).transform(const LineSplitterFrames()),
      );
      Future<void> until(String fragment) async {
        do {
          if (!await frames.moveNext().timeout(
            const Duration(seconds: 12),
            onTimeout: () => fail('Waiting for $fragment: ${screen.lines}'),
          ))
            fail(
              'Ended waiting for $fragment: ${await errors} ${screen.lines}',
            );
          expect(frames.current, isNot(contains('\x1b[36m')));
          screen.write(frames.current);
        } while (!screen.lines.any(
          (row) => fragment == '..' ? row.startsWith('..') : row == fragment,
        ));
      }

      void send(String s) => p.stdin.add(utf8.encode('$s\r'));
      await until(tr('ready'));
      p.stdin.write('draft\x04');
      await until('› draft ');
      p.stdin.write('\x03');
      await until('›  ');
      p.stdin.write('more');
      await until('› more ');
      p.stdin.write('\x03');
      await until('›  ');
      send('Say **hello**');
      await until(tr('ready'));
      expect(screen.lines, contains('hello'));
      send('Stream 1');
      await until('..');
      expect(screen.lines, isNot(contains('streamed')));
      await until(tr('ready'));
      expect(screen.lines.join(), contains('streamed'));
      for (final (key, result) in [('1', 'allowed'), ('3', 'refused')]) {
        send('Permission');
        await until(tr('choose'));
        await Future<void>.delayed(const Duration(milliseconds: 750));

        p.stdin.write(key * 5);
        await until(tr('confirm'));
        expect(screen.lines, isNot(contains(result)));
        p.stdin.write('\r');
        await until(tr('ready'));
        expect(screen.lines, contains(result));
      }
      send('Rename');
      await until(tr('choose'));
      await Future<void>.delayed(const Duration(milliseconds: 750));
      expect(screen.lines.join('\n'), contains('Read the code'));
      expect(screen.lines.join('\n'), contains('Edit src/calc.js'));
      p.stdin.write('1');
      await until(tr('confirm'));
      p.stdin.write('\r');
      await until(tr('ready'));
      expect(screen.lines, contains('✓ Edit src/calc.js'));
      send('Wait');
      await until(tr('working'));
      expect(screen.lines, contains('› Wait'));
      p.stdin.write('\x03');
      await until(tr('stopped'));
      send('Say back');
      await until(tr('ready'));
      expect(screen.lines, contains('back'));
      for (var i = 0; i < 200; i++) {
        send('Say turn-$i');
        await until(tr('ready'));
      }
      expect(screen.lines.where((line) => line == 'hello'), hasLength(1));
      expect(screen.lines.where((line) => line.startsWith('turn-')), [
        for (var i = 0; i < 200; i++) 'turn-$i',
      ]);
      expect(screen.lines.where((line) => line.startsWith('› Say turn-')), [
        for (var i = 0; i < 200; i++) '› Say turn-$i',
      ]);
      p.stdin.write('\x03');
      while (await frames.moveNext()) {
        screen.write(frames.current);
      }
      expect(await p.exitCode, 0);
      expect(screen.visible, isTrue);
      expect(screen.paste, isFalse);
      expect(await errors, isEmpty);
    },
    timeout: const Timeout(Duration(minutes: 2)),
    skip: agent == null
        ? 'Set CANOA_TEST_AGENT to the stdio_agent example'
        : false,
  );
}

class LineSplitterFrames extends StreamTransformerBase<String, String> {
  const LineSplitterFrames();
  @override
  Stream<String> bind(Stream<String> source) async* {
    const end = '\x1b[?2026l';
    var pending = '';
    await for (final data in source) {
      pending += data;
      int i;
      while ((i = pending.indexOf(end)) >= 0) {
        yield pending.substring(0, i + end.length);
        pending = pending.substring(i + end.length);
      }
    }
    if (pending.isNotEmpty) yield pending;
  }
}
