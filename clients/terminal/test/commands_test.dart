@Timeout(Duration(minutes: 3))
library;

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:canoa_client/brand.dart';
import 'package:canoa_terminal/args.dart';
import 'package:canoa_terminal/chat.dart';
import 'package:canoa_terminal/host_run.dart';
import 'package:canoa_terminal/host_session.dart';
import 'package:canoa_terminal/keys.dart';
import 'package:caney_core/chords.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:coqui_acp/coqui_acp.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart';
import 'package:test/test.dart';

import 'folders.dart';
import 'screen.dart';

const _enter = Stroke.chord(Chord('Enter'));
const _down = Stroke.chord(Chord('Down'));

void main() {
  test(
    'Page Up browses the current conversation without changing its draft',
    () async {
      final session = ChatSession(id: 's');
      addTearDown(session.dispose);
      session.apply(
        AcpSessionUpdate('s', {
          'sessionUpdate': 'agent_message_chunk',
          'content': {'type': 'text', 'text': 'Earlier words'},
        }),
      );
      final chat = Conversation(session)..onSessions = () {};
      chat.input.before = 'unsent draft';
      var visible = '';
      chat.render((fixed, live) {
        visible = live
            .expand((line) => line.map((span) => span.text))
            .join('\n');
      });
      final up = await strokes(Stream.value(utf8.encode('\x1b[5~'))).single;
      await chat.press(up);
      expect(visible, contains('History 1'));
      expect(visible, contains('Earlier words'));
      expect(chat.input.text, 'unsent draft');
    },
  );

  test('session options, help, and another conversation', () async {
    final session = ChatSession(id: 's');
    final screen = Screen((columns: 80, rows: 30));
    final renderer = Renderer(screen.write, screen.size);
    final chat = Conversation(session);
    void draw() {
      chat.size = renderer.size;
      chat.render(renderer.draw);
    }

    _options(session, 's');
    await chat.press(const Stroke.typed('/'));
    draw();
    final listed = screen.lines.join('\n');
    expect(listed, matches(RegExp(r'/review +Review the change')));
    expect(listed, matches(RegExp(r'/model +The agent model')));
    expect(listed, isNot(matches(RegExp(r'/model +Model'))));
    expect(listed, matches(RegExp(r'/mode +Mode')));
    expect(listed, matches(RegExp(r'/effort +Effort')));
    expect(listed, contains('/help'));
    expect(listed, contains('/new'));
    expect(listed, isNot(contains('/agent')));

    for (final name in ['resume', 'foryou', 'usage', 'accounts', 'roles', 'copy']) {
      chat.input.clear();
      await chat.press(Stroke.typed('/${name.substring(0, 2)}'));
      draw();
      expect(screen.lines.join('\n'), contains('/$name'));
    }

    chat.input.clear();
    await chat.press(const Stroke.typed('/mode'));
    await chat.press(_enter);
    draw();
    expect(screen.lines.join('\n'), contains('Ask'));
    expect(screen.lines.join('\n'), contains('Edits'));
    await chat.press(_down);
    await chat.press(_enter);
    expect(session.pendingChoices['mode']?.value, 'edits');

    await chat.press(const Stroke.typed('/help'));
    await chat.press(_enter);
    draw();
    final help = screen.lines.join('\n');
    expect(help, contains('Alt+S  ${tr('key.steer')}'));
    expect(help, contains('/new  ${tr('cmd_new')}'));
    expect(help, contains('/sessions  ${tr('cmd_sessions')}'));
    expect(help, contains('/close  ${tr('cmd_close')}'));
    expect(help, contains('/open  ${tr('cmd_open')}'));
    expect(help, contains('/usage  ${tr('cmd_usage')}'));
    expect(help, contains('/accounts  ${tr('cmd_accounts')}'));
    expect(help, contains('/roles  ${tr('cmd_roles')}'));
    expect(help, contains('/copy  ${tr('cmd_copy')}'));
    await chat.press(const Stroke.typed('/new'));
    await chat.press(_enter);
    draw();
    expect(screen.lines, contains(tr('host_only')));

    final plainOut = StringBuffer();
    final plainSession = ChatSession(id: 'p');
    final plain = Conversation(plainSession)..plain = true;
    final plainRenderer = Renderer.plain(
      plainOut.write,
      size: (columns: 80, rows: 24),
    );
    _options(plainSession, 'p');
    await plain.press(const Stroke.typed('/mode'));
    await plain.press(_enter);
    plain.size = plainRenderer.size;
    plain.render(plainRenderer.draw);
    plain.render(plainRenderer.draw);
    expect(plainOut.toString(), contains('1  Ask'));
    expect(plainOut.toString(), contains('2  Edits'));
    expect('1  Ask'.allMatches(plainOut.toString()), hasLength(1));
  });

  test('overrides drive the composer, list and key hints', () async {
    final session = ChatSession(id: 's');
    _options(session, 's');
    final keys = TerminalKeys.fromSections({
      'shortcuts': {'stop_turn_esc': 'F8'},
      'terminal_shortcuts': {'enter': 'F6', 'next_prompt': 'F7', 'left': 'F2'},
    });
    final chat = Conversation(session, keys: keys)
      ..size = (columns: 90, rows: 40);
    const send = Stroke.chord(Chord('F6'));
    final lines = <String>[];
    chat.render((fixed, live) {
      lines.addAll(
        [...fixed, ...live].map((line) => line.map((s) => s.text).join()),
      );
    });
    expect(lines.join('\n'), contains('F6 send'));

    await chat.press(const Stroke.typed('/keys'));
    await chat.press(_enter);
    expect(chat.input.text, '/keys');
    await chat.press(const Stroke.chord(Chord('F2')));
    expect(chat.input.after, 's');
    await chat.press(send);
    expect(lines.join('\n'), contains('F6  ${tr('key.enter')}  [enter]'));
    expect(lines.join('\n'), contains('F8  ${tr('key.stop_turn_esc')}'));

    await chat.press(const Stroke.typed('/mode'));
    await chat.press(send);
    await chat.press(_down);
    await chat.press(const Stroke.chord(Chord('F7')));
    await chat.press(send);
    expect(session.pendingChoices['mode']?.value, 'edits');
  });

  final host = Platform.environment['CANOA_TEST_HOST'];
  final skip = host == null ? 'needs CANOA_TEST_HOST, the built host' : false;
  test('another conversation on the host', () => _switch(host!), skip: skip);
  test(
    'piped input ends the run, and refuses a question',
    () => _pipe(host!),
    skip: skip,
  );
}

void _options(ChatSession session, String id) {
  session.apply(
    AcpSessionUpdate(id, {
      'sessionUpdate': 'config_option_update',
      'configOptions': [
        {
          'id': 'mode',
          'name': 'Mode',
          'category': 'mode',
          'currentValue': 'ask',
          'options': [
            {'value': 'ask', 'name': 'ask'},
            {'value': 'edits', 'name': 'edits'},
          ],
        },
        {
          'id': 'model',
          'name': 'Model',
          'category': 'model',
          'currentValue': 'default',
          'options': [
            {'value': 'default', 'name': 'Default model'},
            {'value': 'fast', 'name': 'Fast'},
          ],
        },
        {
          'id': 'effort',
          'name': 'Effort',
          'category': 'thought_level',
          'currentValue': 'low',
          'options': [
            {'value': 'low', 'name': 'low'},
            {'value': 'high', 'name': 'high'},
          ],
        },
        {
          'id': 'agent',
          'name': 'Agent',
          'category': 'custom',
          'currentValue': 'echo',
          'options': [
            {'value': 'echo', 'name': 'Echo'},
          ],
        },
      ],
    }),
  );
  session.apply(
    AcpSessionUpdate(id, {
      'sessionUpdate': 'available_commands_update',
      'availableCommands': [
        {'name': 'review', 'description': 'Review the change'},
        {'name': 'model', 'description': 'The agent model'},
      ],
    }),
  );
}

/// `/new` and `/resume` against the built host, in a folder this test owns.
Future<void> _switch(String host) async {
  final binary = File(host).absolute;
  final agent = _agentOf(binary);
  final (:root, :home, :work) = await _folders();
  final gone = agent.copySync(
    '${root.path}/gone${Platform.isWindows ? '.exe' : ''}',
  );
  // The scripted agent numbers its sessions, so this one starts past the other's numbers.
  final state = File('${root.path}/gone.json')
    ..writeAsStringSync(
      jsonEncode({
        for (var i = 0; i < 20; i++)
          'taken-$i': {'cwd': root.path, 'title': '', 'history': const []},
      }),
    );
  final config = File('${root.path}/${Brand.configFile}');
  await config.writeAsString('''
[host]
link_idle_seconds = 2

[host.agents.echo]
program = ${jsonEncode(agent.path)}
args = ${jsonEncode(['--scripted', '--state=${root.path}/echo.json'])}
shared = true
shared_idle_seconds = 2

[host.agents.gone]
program = ${jsonEncode(gone.path)}
args = ${jsonEncode(['--scripted', '--state=${state.path}'])}
''');
  final input = StreamController<List<int>>();
  final out = StringBuffer();
  final drive = TerminalDrive(
    bytes: input.stream,
    write: out.write,
    raw: () => () {},
    measure: () => (columns: 80, rows: 24),
    windows: false,
    terminal: false,
    term: 'dumb',
    frame: Duration.zero,
  );
  final running = runHost(
    TuiArgs(
      plain: true,
      host: binary.path,
      agent: 'echo',
      resume: false,
      program: const [],
    ),
    drive: drive,
    workingDirectory: work.path,
    environment: _sandbox(root, home, config),
    includeParentEnvironment: false,
    arguments: ['link', '--config', config.path],
  );
  try {
    await _until(out, tr('ready'));
    input.add(utf8.encode('Say hello\n'));
    // "Say hello" contains "hello". The agent's own line is the reply.
    await _until(out, '\nhello\n');
    input.add(utf8.encode('/new\n'));
    // The ready line is live, and plain mode writes a live line only once.
    await _until(out, tr('opened'), count: 2);
    input.add(utf8.encode('Say fresh\n'));
    await _until(out, '\nfresh\n');
    final second = await openControl(
      binary.path,
      workingDirectory: work.path,
      environment: _sandbox(root, home, config),
      includeParentEnvironment: false,
      arguments: ['link', '--config', config.path],
      language: 'en',
    );
    final text = out.toString();
    final openedAt = text.lastIndexOf(tr('opened'));
    expect(openedAt, greaterThan(0));
    final afterOpen = text.substring(openedAt);
    expect(afterOpen, contains('\nfresh\n'));
    expect(afterOpen, isNot(contains('\nhello\n')));
    final listed = await readSessions(second.control, work.absolute.path);
    expect(listed, isNotEmpty);
    final lost = await openEntry(
      link: second.link,
      control: second.control,
      entry: 'gone',
      cwd: work.absolute.path,
    );
    final lostId = lost.session.sessionId!;
    await lost.connection.prompt(lostId, 'Say kept');
    await lost.releaseSession();
    await second.link.close();
    final earlier = listed.last.sessionId;
    final before = '\nhello\n'.allMatches(text).length;
    input.add(utf8.encode('/resume $earlier\n'));
    await _until(out, tr('viewing', {'title': ''}).trim());
    expect('\nhello\n'.allMatches(out.toString()).length, before);

    // A conversation that cannot open leaves the person in the one they had.
    await _remove(gone);
    input.add(utf8.encode('/resume $lostId\n'));
    await _until(out, '${tr('error')} · ');
    expect('\nhello\n'.allMatches(out.toString()).length, before);
    input.add(utf8.encode('Say again\n'));
    await _until(out, '\nagain\n');
    await input.close();
    expect(await running, 0);
    expect(
      out.toString(),
      contains(tr('sessions_leaving', {'kept': 1, 'ended': 0})),
    );
  } finally {
    await input.close();
    await running.timeout(const Duration(seconds: 20));
    await deleteFolder(root);
  }
}

/// The scripted agent built beside [binary].
File _agentOf(File binary) {
  final agent = File(
    '${binary.parent.uri.resolve('examples/').toFilePath()}${Platform.isWindows ? 'stdio_agent.exe' : 'stdio_agent'}',
  );
  expect(agent.existsSync(), isTrue, reason: agent.path);
  return agent;
}

/// The folders [_sandbox] names, in one the test owns.
Future<({Directory root, Directory home, Directory work})> _folders() async {
  final root = await Directory.systemTemp.createTemp('canoa-tui-cmd-');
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
  return (root: root, home: home, work: work);
}

/// A prompt whose permission nobody can answer, piped into the program itself.
Future<void> _pipe(String host) async {
  final binary = File(host).absolute;
  final agent = _agentOf(binary);
  final (:root, :home, :work) = await _folders();
  final config = File('${root.path}/${Brand.configFile}');
  await config.writeAsString('''
[host]
link_idle_seconds = 2

[host.agents.echo]
program = ${jsonEncode(agent.path)}
args = ["--scripted"]
''');
  Future<(int, String)> run(String lines) async {
    final process = await Process.start(
      Platform.resolvedExecutable,
      [
        File('bin/canoa_tui.dart').absolute.path,
        '--host',
        binary.path,
        '--agent',
        'echo',
        '--plain',
      ],
      workingDirectory: work.path,
      environment: _sandbox(root, home, config),
      includeParentEnvironment: false,
    );
    final out = process.stdout.transform(utf8.decoder).join();
    final problems = process.stderr.transform(utf8.decoder).join();
    process.stdin.write(lines);
    await process.stdin.close();
    try {
      final code = await process.exitCode.timeout(const Duration(seconds: 60));
      return (code, '${await out}\n${await problems}');
    } on TimeoutException {
      process.kill();
      fail('The program did not end:\n${await out}\n${await problems}');
    }
  }

  try {
    final (answered, said) = await run('Say one\nSay two\n');
    expect(answered, 0, reason: said);
    expect(said, allOf(contains('\none'), contains('\ntwo')));
    expect(said, isNot(contains(tr('input_ended'))));

    final (unanswered, refused) = await run('Permission\n');
    expect(unanswered, 2, reason: refused);
    expect(refused, contains(tr('input_ended')));
    expect(refused, contains('\nrefused'));
  } finally {
    await deleteFolder(root);
  }
}

/// Windows refuses to delete a program until its process has ended.
Future<void> _remove(File program) async {
  for (var left = 100; ; left--) {
    try {
      return program.deleteSync();
    } on FileSystemException {
      if (left == 0) rethrow;
      await Future<void>.delayed(const Duration(milliseconds: 100));
    }
  }
}

Future<void> _until(StringBuffer out, String fragment, {int count = 1}) async {
  final deadline = DateTime.now().add(const Duration(seconds: 40));
  while (fragment.allMatches(out.toString()).length < count) {
    if (DateTime.now().isAfter(deadline)) {
      fail('Waiting for $fragment ($count):\n$out');
    }
    await Future<void>.delayed(const Duration(milliseconds: 30));
  }
}

Map<String, String> _sandbox(Directory root, Directory home, File config) {
  final systemRoot = Platform.environment['SystemRoot'] ?? r'C:\Windows';
  final path = Platform.isWindows
      ? '$systemRoot\\System32;$systemRoot'
      : '/usr/bin:/bin';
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
  return {
    ...env,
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
