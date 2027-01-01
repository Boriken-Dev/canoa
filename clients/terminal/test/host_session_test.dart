// A session this terminal opens, seen by a second `canoa link`, and opened again.
// CANOA_TEST_HOST names a built canoa, with examples/stdio_agent beside it. Without it these are skipped.
@Timeout(Duration(minutes: 3))
library;

import 'dart:convert';
import 'dart:io';

import 'package:canoa_client/brand.dart';
import 'package:canoa_client/control/control_client.dart';
import 'package:canoa_client/control/program_link.dart';
import 'package:canoa_terminal/chat.dart';
import 'package:canoa_terminal/host_session.dart';
import 'package:test/test.dart';

void main() {
  final host = Platform.environment['CANOA_TEST_HOST'];
  final skip = host == null || !File(host).existsSync()
      ? 'CANOA_TEST_HOST names a built canoa'
      : null;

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

  test('the first answer settles', () async {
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
        final watch = watchAnswers(other, lines.add);
        final sent = asked.session.send('Permission');
        await _until(
          () =>
              asked.session.pendingPermissions.isNotEmpty &&
              other.session.pendingPermissions.isNotEmpty,
        );
        expect(
          asked.session.choosePermission(
            asked.session.pendingPermissions.first.options.first,
          ),
          isTrue,
        );
        await _until(
          () => lines.isNotEmpty && other.session.pendingPermissions.isEmpty,
        );
        expect(lines, [tr('elsewhere')]);
        expect(other.session.pendingPermissions, isEmpty);
        await sent;
        await _until(
          () => asked.session.messages.any(
            (message) => message.text == 'allowed',
          ),
        );
        await watch.cancel();
        await asked.close();
        await other.close();
      } finally {
        await second.link.close();
        await first.link.close();
      }
    });
  }, skip: skip);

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

Future<void> _until(bool Function() done) async {
  final until = DateTime.now().add(const Duration(seconds: 30));
  while (!done()) {
    if (DateTime.now().isAfter(until)) fail('timed out waiting');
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
  body,
) async {
  final binary = File(host).absolute;
  final agent = File(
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
  await config.writeAsString('''
[host]
link_idle_seconds = 2

[host.agents.echo]
program = ${jsonEncode(agent.path)}
args = ["--scripted"]
shared = true
shared_idle_seconds = 1
''');
  try {
    await body(_sandbox(root, home, config), work, binary.path, config);
  } finally {
    if (root.existsSync()) {
      try {
        root.deleteSync(recursive: true);
      } on FileSystemException {
        // The host may still be writing its last line. The idle limit ends it.
      }
    }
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
