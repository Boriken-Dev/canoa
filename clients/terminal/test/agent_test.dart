import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'package:canoa_terminal/chat.dart';
import 'package:test/test.dart';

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
      final output = p.stdout.transform(utf8.decoder).join();
      expect(await p.exitCode, 1);
      final data = await output;
      expect(data, isNot(contains('\x1b')));
      expect(data, contains(silent ? '17' : 'first out of room'));
    });
  }
  final agent = Platform.environment['CANOA_TEST_AGENT'];
  test(
    'agent EOF during startup says why, in plain text',
    () async {
      final binary = Platform.environment['CANOA_TEST_TUI'];
      final p = await Process.start(binary ?? Platform.resolvedExecutable, [
        if (binary == null) 'bin/canoa_tui.dart',
        agent!,
        '--version',
      ]);
      final output = p.stdout.transform(utf8.decoder).join();
      expect(await p.exitCode, 1);
      final data = await output;
      expect(data, isNot(contains('\x1b')));
      expect(data, contains('ACP:'));
    },
    skip: agent == null
        ? 'Set CANOA_TEST_AGENT to the stdio_agent example'
        : false,
  );
  test(
    'a pipe gets each answer before the program ends',
    () async {
      final tmp = await Directory.current.createTemp('terminal-test-');
      addTearDown(() => tmp.delete(recursive: true));
      final config = File('${tmp.path}/terminal.cfg');
      await config.writeAsString('[terminal_shortcuts]\nenter = "F5"\n');
      final binary = Platform.environment['CANOA_TEST_TUI'];
      final p = await Process.start(
        binary ?? Platform.resolvedExecutable,
        [
          if (binary == null) 'bin/canoa_tui.dart',
          agent!,
          '--scripted',
          '--state=${tmp.path}/state',
        ],
        environment: {
          'NO_COLOR': '1',
          'CANOA_CONFIG': config.path,
          'AGENTIC_PEER_HOME': tmp.path,
        },
      );
      addTearDown(() async {
        if (p.kill()) await p.exitCode;
      });
      final out = StringBuffer();
      final errors = p.stderr.transform(utf8.decoder).join();
      final done = p.stdout.transform(utf8.decoder).listen(out.write);
      Future<void> until(String fragment) async {
        final deadline = DateTime.now().add(const Duration(seconds: 12));
        while (!out.toString().contains(fragment)) {
          if (DateTime.now().isAfter(deadline)) {
            fail('Waiting for $fragment:\n$out');
          }
          await Future<void>.delayed(const Duration(milliseconds: 30));
        }
      }

      Future<void> send(String line) async {
        p.stdin.writeln(line);
        await p.stdin.flush();
      }

      await until(tr('ready'));
      await send('/keys');
      await until('Enter  ${tr('key.enter')}  [enter]');
      await send('Say **hello**');
      await until('\nhello\n');
      expect(out.toString().split('\n').where((line) => line == 'hello'), [
        'hello',
      ]);
      await send('Stream 1');
      await until('streamed');
      expect(out.toString(), contains('..'));
      for (final (key, result) in [('1', 'allowed'), ('3', 'refused')]) {
        await send('Permission');
        await until(tr('choose'));
        await Future<void>.delayed(const Duration(milliseconds: 750));
        await send(key);
        await until(result);
      }
      await send('Rename');
      await until(tr('choose'));
      await Future<void>.delayed(const Duration(milliseconds: 750));
      expect(out.toString(), contains('Read the code'));
      expect(out.toString(), contains('Edit src/calc.js'));
      await send('1');
      await until('✓ Edit src/calc.js');
      for (var i = 0; i < 200; i++) {
        await send('Say turn-$i');
        await until('\nturn-$i\n');
      }
      expect(out.toString().split('\n').where((line) => line == 'hello'), [
        'hello',
      ]);
      expect(
        out.toString().split('\n').where((line) => line.startsWith('turn-')),
        [for (var i = 0; i < 200; i++) 'turn-$i'],
      );
      expect(
        out
            .toString()
            .split('\n')
            .where((line) => line.startsWith('› Say turn-')),
        [for (var i = 0; i < 200; i++) '› Say turn-$i'],
      );
      await p.stdin.close();
      await done.asFuture<void>();
      expect(await p.exitCode, 0);
      expect(out.toString(), isNot(contains('\x1b')));
      expect(await errors, isEmpty);
    },
    timeout: const Timeout(Duration(minutes: 2)),
    skip: agent == null
        ? 'Set CANOA_TEST_AGENT to the stdio_agent example'
        : false,
  );
  test(
    'lines sent at once are all answered, and a question left open is refused',
    () async {
      final tmp = await Directory.current.createTemp('terminal-test-');
      addTearDown(() => tmp.delete(recursive: true));
      final binary = Platform.environment['CANOA_TEST_TUI'];
      Future<(int, String)> piped(String lines) async {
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
        final out = p.stdout.transform(utf8.decoder).join();
        unawaited(p.stderr.drain<void>());
        p.stdin.write(lines);
        await p.stdin.close();
        return (await p.exitCode, await out);
      }

      final (said, answers) = await piped('Say one\nSay two\nSay three\n');
      expect(said, 0);
      for (final answer in ['one', 'two', 'three']) {
        expect(answers.split('\n').where((line) => line == answer), [answer]);
      }
      final (asked, refusal) = await piped('Permission\n');
      expect(asked, 2);
      expect(refusal, contains(tr('input_ended')));
      expect(refusal, contains('refused'));
    },
    timeout: const Timeout(Duration(minutes: 1)),
    skip: agent == null
        ? 'Set CANOA_TEST_AGENT to the stdio_agent example'
        : false,
  );
}
