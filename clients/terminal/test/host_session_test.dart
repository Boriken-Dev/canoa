// A session this terminal opens, seen by a second `canoa link`, and opened again.
// CANOA_TEST_HOST names a built canoa, with examples/stdio_agent beside it. Without it these are skipped.
@Timeout(Duration(minutes: 3))
library;

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:canoa_client/brand.dart';
import 'package:canoa_client/acp/delegate.dart';
import 'package:canoa_client/control/control_client.dart';
import 'package:canoa_client/control/program_link.dart';
import 'package:canoa_client/ledger/host_conversation.dart';
import 'package:canoa_terminal/args.dart';
import 'package:canoa_terminal/chat.dart';
import 'package:canoa_terminal/conversation_handoff.dart';
import 'package:canoa_terminal/host_run.dart';
import 'package:canoa_terminal/host_session.dart';
import 'package:caney_core/chords.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:test/test.dart';

import 'folders.dart';
import 'screen.dart';

void main() {
  final host = Platform.environment['CANOA_TEST_HOST'];
  final skip = host == null || !File(host).existsSync()
      ? 'CANOA_TEST_HOST names a built canoa'
      : null;

  test('the terminal opts in, answers a child, and reads its result', () async {
    await _withHost(host!, (env, work, binary, config) async {
      final opened = await _open(binary, work, env, config);
      try {
        final chat = await openEntry(
          link: opened.link,
          control: opened.control,
          entry: 'echo',
          cwd: work.path,
        );
        final view = Conversation(chat.session, subagents: chat.subagents)
          ..plain = true;
        final screen = StringBuffer();
        void paint(Iterable<Line> fixed, Iterable<Line> live) {
          for (final line in fixed) {
            screen.writeln(line.map((span) => span.text).join());
          }
        }

        chat.session.addListener(() => view.render(paint));
        final start = chat.session.send(
          'CallOn canoa-delegate delegate_task '
          '{"source":"worker","title":"Proofread","task":"Permission"}',
        );
        await start;
        await _until(
          () => chat.session.pendingPermissions.isNotEmpty,
          waitingFor: () => screen.toString(),
        );
        expect(screen.toString(), contains('Proofread asks'));
        final task = chat.subagents.tasks.all.single;
        expect(task.source, 'worker');
        expect(chat.session.answerPermission(allow: true), isTrue);
        await _until(
          () => task.phase.ended,
          waitingFor: () => task.message ?? '',
        );
        expect(task.phase, TaskPhase.completed);
        expect(task.result, isNotEmpty);
        expect(screen.toString(), isNot(contains('\n${task.result}\n')));
        await view.press(Stroke.typed('/subagents'));
        await view.press(const Stroke.chord(Chord('Enter')));
        expect(screen.toString(), contains('1  Proofread'));
        await view.press(Stroke.typed('/subagents 1'));
        await view.press(const Stroke.chord(Chord('Enter')));
        expect(screen.toString(), contains(task.result!));
        view.hide();
        await chat.close();
      } finally {
        await opened.link.close();
      }
    }, worker: true);
  }, skip: skip);

  test('one link keeps two conversations with the same agent', () async {
    await _withHost(host!, (env, work, binary, config) async {
      final opened = await _open(binary, work, env, config);
      Future<LinkedChat> chat() => openEntry(
        link: opened.link,
        control: opened.control,
        entry: 'echo',
        cwd: work.path,
      );
      try {
        final first = await chat();
        final second = await chat();
        expect(second.session.sessionId, isNot(first.session.sessionId));
        await first.releaseSession();
        await second.session.send('Say hello');
        await _until(
          () =>
              second.session.messages.any((message) => message.text == 'hello'),
        );
        await second.close();
      } finally {
        await opened.link.close();
      }
    });
  }, skip: skip);

  for (final plain in [false, true]) {
    test('switch and close conversations, plain=$plain', () async {
      await _withHost(host!, (env, work, binary, config) async {
        final input = StreamController<List<int>>();
        final screen = Screen((columns: 100, rows: 24));
        final printed = StringBuffer();
        final programs = <List<String>>[];
        var bells = 0;
        final drive = TerminalDrive(
          bytes: input.stream,
          write: (text) {
            if (plain) {
              printed.write(text);
            } else if (text == '\x07') {
              bells++;
            } else {
              screen.write(text);
            }
          },
          raw: () => () {},
          measure: () => screen.size,
        );
        final running = runHost(
          TuiArgs.parse(['--host', binary, if (plain) '--plain']),
          drive: drive,
          workingDirectory: work.path,
          environment: env,
          includeParentEnvironment: false,
          arguments: ['link', '--config', config.path],
          runProgram: (path, arguments) async {
            expect(path, binary);
            programs.add(arguments);
            return ProcessResult(0, 0, '', '');
          },
          openBrowser: (_) async => fail('The browser must not start'),
        );
        String output() => plain ? printed.toString() : screen.lines.join('\n');
        String viewport() =>
            screen.lines.reversed.take(24).toList().reversed.join('\n');
        Future<void> see(String text) => _until(
          () => output().contains(text),
          waitingFor: () => '$text in ${output()}',
        );
        void type(String text) => input.add(utf8.encode(text));
        void line(String text) => type('$text${plain ? '\n' : '\r'}');
        int occurrences(String text) => text.allMatches(output()).length;
        try {
          await see(tr('opened'));
          line('Say first answer');
          await _until(() => output().split('\n').contains('first answer'));
          final gate = File('${work.path}/ready');
          line(
            'Steps Until ${gate.path} ;; Narrate hidden answer | after the tool ;; Permission',
          );
          if (!plain) {
            await see('Working');
            line('Say queued while waiting');
            await see('1  Say queued while waiting');
            line('/open');
            await see(tr('open_queue'));
            await see(tr('open_no_web'));
            expect(programs, [
              ['ui', '--locate'],
            ]);
            type('\r');
            await _until(() => programs.length == 2);
            expect(programs.last.take(2), ['ui', '--conversation']);
            expect(HostConversation.parse(programs.last.last)?.entry, 'echo');
          }
          line('/new');
          await _until(() => occurrences(tr('opened')) == 2);
          if (!plain) {
            line('Say second before');
            await _until(() => output().split('\n').contains('second before'));
            type('unsent second draft');
          }
          await gate.writeAsString('');
          await see('needs you. Open /sessions');
          await see('1 needs you');
          expect(output(), isNot(contains('\nhidden answer')));
          if (plain) {
            line('/sessions');
          } else {
            type('\x1bo');
          }
          await see('Needs you');
          final list = plain ? output() : viewport();
          expect(list, matches(RegExp(r'1 +.*Needs you[\s\S]*2 +.*Idle')));
          if (!plain) {
            type('\x1b');
            await _until(
              () =>
                  viewport().contains('unsent second draft') &&
                  !viewport().contains(tr('cmd_sessions')),
              waitingFor: () => 'the draft outside the list in ${viewport()}',
            );
            type('\x1b[5~');
            await _until(
              () => viewport().contains('History 1'),
              waitingFor: () => 'the history page in ${viewport()}',
            );
            type('\x1bo');
            await _until(() => viewport().contains(tr('cmd_sessions')));
            type('\x1b[B\r');
          } else {
            line('1');
          }
          await _until(
            () => output().split('\n').contains('hidden answer'),
            waitingFor: () => 'the background reply in ${output()}',
          );
          await see('${tr('permission')} · ');
          if (!plain)
            expect(viewport(), contains('1  Say queued while waiting'));
          expect(occurrences('needs you. Open /sessions'), 1);
          expect(bells, plain ? 0 : 1);
          if (!plain) {
            type('\x1bo');
            await _until(() => viewport().contains(tr('cmd_sessions')));
            type('3\r');
          } else {
            line('/sessions');
            await _until(() => occurrences(tr('cmd_sessions')) == 2);
            line('3');
          }
          if (!plain) {
            await _until(
              () =>
                  viewport().startsWith(tr('cmd_close')) ||
                  viewport().contains('\n${tr('cmd_close')}\n'),
            );
          }
          line('1');
          if (!plain) {
            await _until(() => viewport().contains('History 1'));
            type('\x1b');
            await _until(() => viewport().contains('unsent second draft'));
            type('\x03');
            await _until(() => !viewport().contains('unsent second draft'));
          } else {
            await _until(
              () => occurrences(tr('viewing', {'title': ''}).trim()) == 2,
            );
          }
          line('Say second answer');
          await _until(() => output().split('\n').contains('second answer'));
          line('/close');
          expect(await running, 0);
          expect(
            output().split('\n').where((line) => line == 'first answer'),
            hasLength(1),
          );
        } finally {
          await input.close();
          await running;
        }
      });
    }, skip: skip);
  }

  test('a session begun in the terminal is listed by a second link', () async {
    await _withHost(host!, (env, work, binary, config) async {
      final first = await _open(binary, work, env, config);
      final second = await _open(binary, work, env, config);
      try {
        final chat = await openEntry(
          link: first.link,
          control: first.control,
          entry: 'echo',
          cwd: work.absolute.path,
        );
        await chat.session.send('Say hello');
        await _until(
          () => chat.session.messages.any((message) => message.text == 'hello'),
        );
        final id = chat.session.sessionId;
        expect(id, isNotNull);
        final listed = await _untilSessions(
          second.control,
          work.absolute.path,
          id!,
        );
        expect(listed.first.sessionId, id, reason: 'newest first');
        expect(listed.first.entry, 'echo');
        await chat.close();
      } finally {
        await second.link.close();
        await first.link.close();
      }
    });
  }, skip: skip);

  test('a configuration the host refuses is named', () async {
    await _withHost(host!, (env, work, binary, config) async {
      await config.writeAsString('[host]\nno_such_setting = 1\n');
      final ran = await Process.run(
        Platform.resolvedExecutable,
        ['bin/canoa_tui.dart', '--host', binary, '--plain'],
        environment: env,
        includeParentEnvironment: false,
      );
      expect(ran.exitCode, 1);
      expect(ran.stderr, contains('a setting this host does not know'));
      expect(ran.stderr, isNot(contains('Unhandled')));
    });
  }, skip: skip);

  test('lines typed before the conversation opens are answered', () async {
    await _withHost(host!, (env, work, binary, config) async {
      await config.writeAsString('''

[shortcuts]
palette = "Mod+K"
show_changes = "F8"

[terminal_shortcuts]
enter = "F5"
editor = "Cmd+E"
steer = "F6"
unqueue = "F6"
typo = "F10"
''', mode: FileMode.append);
      final ran = await Process.start(
        Platform.resolvedExecutable,
        ['bin/canoa_tui.dart', '--host', binary, '--plain'],
        environment: env,
        includeParentEnvironment: false,
      );
      ran.stdin.write('/keys\nSay hello\n/keys\nSay goodbye\n');
      await ran.stdin.close();
      final said = await ran.stdout.transform(utf8.decoder).join();
      expect(await ran.exitCode, 0);
      expect(said, startsWith(tr('opened')));
      expect(said, contains('F8  ${tr('key.show_changes')}'));
      expect(said, contains('F5  ${tr('key.enter')}'));
      final warning = tr('keys_rejected', {
        'ids': 'typo, editor, steer, unqueue',
      });
      expect(
        said.split('\n').where((line) => line.trim() == warning),
        hasLength(1),
      );
      expect(said, contains('› Say hello\n'));
      expect(said, contains('› Say goodbye\n'));
      expect(said, matches(RegExp(r'^hello$[^]*^goodbye$', multiLine: true)));
    });
  }, skip: skip);

  test(
    'another client can send and answer while the terminal stays attached',
    () async {
      await _withHost(host!, (env, work, binary, config) async {
        final first = await _open(binary, work, env, config);
        final second = await _open(binary, work, env, config);
        try {
          final asked = await openEntry(
            link: first.link,
            control: first.control,
            entry: 'echo',
            cwd: work.absolute.path,
          );
          final id = asked.session.sessionId;
          expect(id, isNotNull);
          final other = await openEntry(
            link: second.link,
            control: second.control,
            entry: 'echo',
            cwd: work.absolute.path,
            resumeId: id,
          );
          final lines = <String>[];
          final watch = watchAnswers(asked, lines.add);
          await other.session.send('Say message from the second client');
          await _until(
            () => asked.session.messages.any(
              (message) => message.text == 'message from the second client',
            ),
          );
          expect(
            asked.session.messages.where(
              (message) => message.text == 'Say message from the second client',
            ),
            hasLength(1),
          );
          final sent = asked.session.send('Permission');
          await _until(
            () =>
                asked.session.pendingPermissions.isNotEmpty &&
                other.session.pendingPermissions.isNotEmpty,
          );
          expect(
            other.session.choosePermission(
              other.session.pendingPermissions.first.options.first,
            ),
            isTrue,
          );
          await _until(
            () => lines.isNotEmpty && asked.session.pendingPermissions.isEmpty,
          );
          expect(lines, [tr('elsewhere')]);
          expect(asked.session.pendingPermissions, isEmpty);
          await sent;
          await _until(
            () => asked.session.messages.any(
              (message) => message.text == 'allowed',
            ),
          );
          await asked.session.send('Say back in the terminal');
          await _until(
            () => other.session.messages.any(
              (message) => message.text == 'back in the terminal',
            ),
          );
          final madeElsewhere = await openEntry(
            link: second.link,
            control: second.control,
            entry: 'echo',
            cwd: work.absolute.path,
          );
          await madeElsewhere.session.send('Say new from another client');
          final listed = await _untilSessions(
            first.control,
            work.absolute.path,
            madeElsewhere.session.sessionId!,
          );
          expect(
            listed.any(
              (row) => row.sessionId == madeElsewhere.session.sessionId,
            ),
            isTrue,
          );
          await madeElsewhere.close();
          await watch.cancel();
          await asked.close();
          await other.close();
        } finally {
          await second.link.close();
          await first.link.close();
        }
      });
    },
    skip: skip,
  );

  test(
    'a link reports the bound web address and the ask notice page',
    () async {
      await _withHost(host!, (env, work, binary, config) async {
        final site = File(binary).parent.parent.parent.uri
            .resolve('crates/canoa-host/tests/site/')
            .toFilePath();
        await config.writeAsString('''

[host.web]
dir = ${jsonEncode(site)}
listen = "127.0.0.1:0"

[notifications]
ask = ["phone"]

[notifications.notifiers.phone]
provider = "ntfy"
settings = { topic = "example", page = "https://phone.test/chat/" }
''', mode: FileMode.append);
        final opened = await _open(binary, work, env, config);
        try {
          const target = HostConversation('echo', 's1');
          final handoff = await ConversationHandoff.load(
            target,
            link: opened.link,
            control: opened.control,
            locate: () async => null,
            desktop: (_) async => fail('The desktop must not start'),
            browser: (_) async => fail('The browser must not start'),
          );
          expect(handoff.web?.host, 'localhost');
          expect(handoff.web?.port, isPositive);
          expect(handoff.web?.queryParameters, {'conversation': target.key});
          expect(handoff.phone, [target.at('https://phone.test/chat/')]);
        } finally {
          await opened.link.close();
        }
      });
    },
    skip: skip,
  );

  test('resume shows the earlier conversation', () async {
    await _withHost(host!, (env, work, binary, config) async {
      final opened = await _open(binary, work, env, config);
      try {
        final chat = await openEntry(
          link: opened.link,
          control: opened.control,
          entry: 'echo',
          cwd: work.absolute.path,
        );
        await chat.session.send('Say hello');
        await _until(
          () => chat.session.messages.any((message) => message.text == 'hello'),
        );
        final id = chat.session.sessionId!;
        await chat.close();
        final control = ControlClient(
          await opened.link.open('@control'),
          timeout: const Duration(seconds: 90),
          language: () => 'en',
        );
        final again = await openEntry(
          link: opened.link,
          control: control,
          entry: 'echo',
          cwd: work.absolute.path,
          resumeId: id,
        );
        expect(
          again.session.messages.map((message) => message.text),
          contains('Say hello'),
        );
        expect(
          again.session.messages.map((message) => message.text),
          contains('hello'),
        );
        await again.session.send('Say again');
        await _until(
          () =>
              again.session.messages.any((message) => message.text == 'again'),
        );
        await again.close();
      } finally {
        await opened.link.close();
      }
    });
  }, skip: skip);

  test(
    'real host serves /usage, /accounts, and starts a conversation on a role from /roles',
    () async {
      await _withHost(host!, (env, work, binary, config) async {
        await config.writeAsString('''

[host.disabled]
account_provider = ["antigravity_accounts", "claude_accounts", "codex_accounts", "grok_accounts", "pi_accounts"]
agent_vendor = ["antigravity", "claude", "codex", "grok", "opencode", "pi"]

[host.roles.helper]
title = "Helper"
members = [{ agent = "echo" }]
''', mode: FileMode.append);
        final input = StreamController<List<int>>();
        final printed = StringBuffer();
        final drive = TerminalDrive(
          bytes: input.stream,
          write: printed.write,
          raw: () => () {},
          measure: () => (columns: 100, rows: 24),
          windows: false,
          terminal: false,
          term: 'dumb',
          frame: Duration.zero,
        );
        final hostEnv = {
          ...env,
          for (final name in ['USERNAME', 'USERDOMAIN'])
            if (Platform.environment[name] case final value?
                when value.isNotEmpty)
              name: value,
        };
        final running = runHost(
          TuiArgs.parse(['--host', binary, '--agent', 'echo', '--plain']),
          drive: drive,
          workingDirectory: work.path,
          environment: hostEnv,
          includeParentEnvironment: false,
          arguments: ['link', '--config', config.path],
          runProgram: (_, _) async => ProcessResult(0, 1, '', ''),
        );
        Future<void> see(String text) => _until(
          () => printed.toString().contains(text),
          waitingFor: () => '$text in ${printed.toString()}',
        );
        void line(String text) => input.add(utf8.encode('$text\n'));
        try {
          await see(tr('opened'));
          line('/usage');
          await see(tr('usage_empty'));
          line('/accounts');
          await see(tr('accounts_empty'));
          expect(printed.toString(), contains('${Brand.program} accounts'));
          line('/roles');
          await see('1  Helper');
          line('1');
          await see(tr('roles_start'));
          line('1');
          await see('Helper');
          await see(tr('role.served_by', {'member': 'echo', 'role': 'Helper'}));
          line('Say via role');
          await _until(() => printed.toString().split('\n').contains('via role'));
          await input.close();
          expect(await running, 0);
        } finally {
          await input.close();
          await running.timeout(const Duration(seconds: 20));
        }
      });
    },
    skip: skip,
  );
}

Future<({ProgramLink link, ControlClient control})> _open(
  String binary,
  Directory work,
  Map<String, String> env,
  File config,
) {
  return openControl(
    binary,
    workingDirectory: work.path,
    environment: env,
    includeParentEnvironment: false,
    arguments: ['link', '--config', config.path],
    language: 'en',
  );
}

/// Polls until [id] is in the host's list for [cwd]. The record is written as the turn ends.
Future<List<ListedSession>> _untilSessions(
  ControlClient control,
  String cwd,
  String id,
) async {
  final until = DateTime.now().add(const Duration(seconds: 30));
  while (DateTime.now().isBefore(until)) {
    final listed = await readSessions(control, cwd);
    if (listed.any((session) => session.sessionId == id)) return listed;
    await Future<void>.delayed(const Duration(milliseconds: 200));
  }
  fail('the session was not listed');
}

Future<void> _until(
  bool Function() done, {
  String Function()? waitingFor,
}) async {
  final until = DateTime.now().add(const Duration(seconds: 30));
  while (!done()) {
    if (DateTime.now().isAfter(until)) {
      fail('timed out waiting ${waitingFor?.call() ?? ''}');
    }
    await Future<void>.delayed(const Duration(milliseconds: 50));
  }
}

/// A home, a configuration and a PATH that are this test's, never the person's.
Future<void> _withHost(
  String host,
  Future<void> Function(
    Map<String, String> env,
    Directory work,
    String binary,
    File config,
  )
  body, {
  bool worker = false,
}) async {
  final binary = File(host).absolute;
  final agent = File(
    Platform.environment['CANOA_TEST_AGENT'] ??
        '${binary.parent.uri.resolve('examples/').toFilePath()}${Platform.isWindows ? 'stdio_agent.exe' : 'stdio_agent'}',
  );
  expect(agent.existsSync(), isTrue, reason: agent.path);
  final root = await Directory.systemTemp.createTemp('canoa-tui-test-');
  final home = Directory('${root.path}/home')..createSync();
  final work = Directory('${root.path}/work')..createSync();
  for (final name in [
    'config',
    'data',
    'cache',
    't',
    'claude',
    'codex',
    'system',
  ]) {
    Directory('${root.path}/$name').createSync();
  }
  final config = File('${root.path}/${Brand.configFile}');
  final state = '${root.path}/agent-state.json';
  await config.writeAsString('''
[host]
link_idle_seconds = 2

[host.agents.echo]
program = ${jsonEncode(agent.path)}
args = ["--scripted", ${jsonEncode('--state=$state')}${worker ? ', "--mcp-http"' : ''}]
shared = true
shared_idle_seconds = 1
${worker ? '''
listen = "127.0.0.1:0"

[host.agents.worker]
program = ${jsonEncode(agent.path)}
args = ["--scripted", "--mcp-http"]
listen = "127.0.0.1:0"
''' : ''}
''');
  try {
    await body(_sandbox(root, home, config), work, binary.path, config);
  } on Object {
    final log = File('${home.path}/link-host.log');
    if (await log.exists()) {
      final lines = await log.readAsLines();
      print(lines.reversed.take(16).toList().reversed.join('\n'));
    }
    rethrow;
  } finally {
    await deleteFolder(root);
  }
}

Map<String, String> _systemOnly() {
  final env = <String, String>{};
  for (final name in [
    'SystemRoot',
    'WINDIR',
    'PATH',
    'PATHEXT',
    'COMSPEC',
    'SystemDrive',
  ]) {
    final value = Platform.environment[name];
    if (value != null && value.isNotEmpty) env[name] = value;
  }
  return env;
}

Map<String, String> _sandbox(Directory root, Directory home, File config) {
  final systemRoot = Platform.environment['SystemRoot'] ?? r'C:\Windows';
  final path = Platform.isWindows
      ? '$systemRoot\\System32;$systemRoot'
      : '/usr/bin:/bin';
  return {
    ..._systemOnly(),
    'PATH': path,
    'HOME': home.path,
    'USERPROFILE': home.path,
    'APPDATA': '${root.path}/config',
    'LOCALAPPDATA': '${root.path}/data',
    'XDG_CONFIG_HOME': '${root.path}/config',
    'XDG_DATA_HOME': '${root.path}/data',
    'XDG_CACHE_HOME': '${root.path}/cache',
    'TEMP': '${root.path}/t',
    'TMP': '${root.path}/t',
    'TMPDIR': '${root.path}/t',
    'AGENTIC_PEER_HOME': home.path,
    'CANOA_CONFIG': config.path,
    'CLAUDE_CONFIG_DIR': '${root.path}/claude',
    'CODEX_HOME': '${root.path}/codex',
    'GUACARA_NO_REAL_STORE': '1',
    if (Platform.isWindows) 'PROGRAMDATA': '${root.path}/system',
  };
}
