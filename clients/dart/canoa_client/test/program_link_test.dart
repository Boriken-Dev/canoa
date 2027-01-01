// `canoa link` from this package, against the host's scripted agent, in a home of the test's own.
// CANOA_TEST_HOST names a built canoa, with examples/stdio_agent beside it. Without it the host test is skipped.
@Timeout(Duration(minutes: 3))
library;

import 'dart:convert';
import 'dart:io';

import 'package:canoa_client/brand.dart';
import 'package:canoa_client/control/host_link.dart';
import 'package:canoa_client/control/program_link.dart';
import 'package:canoa_client/l10n/base_text.dart';
import 'package:caney_core/caney_core.dart' show AppWords;
import 'package:coqui_acp/coqui_acp.dart';
import 'package:test/test.dart';

void main() {
  test('an exit is said in English and Spanish', () {
    final english = AppWords('en', app: canoaWords, brand: canoaBrand);
    final spanish = AppWords('es', app: canoaWords, brand: canoaBrand);
    expect(linkWords('en', code: 0), english('link.ended'));
    expect(linkWords('en', code: 2), english('link.config'));
    expect(linkWords('en', code: 3), english('link.held'));
    expect(linkWords('es', code: 1), spanish('link.host_ended'));
    expect(linkWords('es', reason: 'refused'), spanish('link.refused'));
    expect(linkWords('en', reason: 'revoked', text: 'the host is stopping'), english('link.stopping'));
    expect(linkWords('en', code: 1, stderr: 'the home is held\n'), 'the home is held');
  });

  test('a missing link program is said in words', () async {
    final missing = 'canoa-link-missing-${DateTime.now().microsecondsSinceEpoch}';
    await expectLater(
      ProgramLink.start(missing, language: 'en', includeParentEnvironment: false, environment: _systemOnly()),
      throwsA(
        isA<ProgramEnded>().having((error) => error.message, 'message', contains(missing)),
      ),
    );
  });

  final host = Platform.environment['CANOA_TEST_HOST'];
  final skip = host == null || !File(host).existsSync() ? 'CANOA_TEST_HOST names a built canoa' : null;

  test('a link to stdio_agent through canoa link opens a session', () async {
    final binary = File(host!).absolute;
    final agent = File(
      '${binary.parent.uri.resolve('examples/').toFilePath()}${Platform.isWindows ? 'stdio_agent.exe' : 'stdio_agent'}',
    );
    expect(agent.existsSync(), isTrue, reason: agent.path);
    final root = await Directory.systemTemp.createTemp('canoa-link-test-');
    final home = Directory('${root.path}/home')..createSync();
    final work = Directory('${root.path}/work')..createSync();
    for (final name in ['config', 'data', 'cache', 't', 'claude', 'codex', 'system']) {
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
    final env = _sandbox(root, home, config);
    ProgramLink? link;
    try {
      link = await ProgramLink.start(
        binary.path,
        arguments: ['link', '--config', config.path],
        workingDirectory: work.path,
        environment: env,
        includeParentEnvironment: false,
        language: 'en',
      );
      final control = await link.open('@control');
      final asked = await _rpc(control, 'config/get', {'section': 'host'});
      final value = (asked['value'] as Map)['agents'] as Map;
      expect(value.containsKey('echo'), isTrue);

      final session = await link.open('echo');
      final client = AcpClient(
        incoming: session.messages,
        send: session.send,
        clientName: Brand.shortName,
        requestTimeout: const Duration(seconds: 90),
      );
      await client.initialize();
      final opened = await client.openSession(cwd: work.absolute.path);
      final said = StringBuffer();
      final updates = client.updates.listen((update) {
        if (update.kind == 'agent_message_chunk') said.write(update.text ?? '');
      });
      await client.prompt(opened.id, 'Say hello');
      await updates.cancel();
      expect(said.toString(), 'hello');

      final refused = await link.open('no-such-agent');
      await expectLater(
        refused.messages.first,
        throwsA(isA<ProgramEnded>().having((error) => error.reason, 'reason', 'refused')),
      );
      await refused.close();
      await session.close();
      await control.close();
    } finally {
      await link?.close();
      final words = await link?.ended;
      expect(words, isNotEmpty);
      // The host's idle limit ends it, and only then are its files closed.
      for (var tries = 0; root.existsSync() && tries < 75; tries++) {
        try {
          root.deleteSync(recursive: true);
        } on FileSystemException {
          await Future<void>.delayed(const Duration(milliseconds: 200));
        }
      }
    }
  }, skip: skip);
}

/// One JSON-RPC request on a link, and its result object.
Future<Map<String, Object?>> _rpc(HostLink link, String method, Map<String, Object?> params) async {
  final answer = link.messages.firstWhere((message) {
    final decoded = jsonDecode(message);
    return decoded is Map && decoded['id'] == 1 && decoded.containsKey('result');
  });
  await link.send(jsonEncode({'jsonrpc': '2.0', 'id': 1, 'method': method, 'params': params}));
  final decoded = jsonDecode(await answer.timeout(const Duration(seconds: 90)));
  if (decoded is! Map || decoded['result'] is! Map) {
    fail('no result: $decoded');
  }
  return (decoded['result'] as Map).cast<String, Object?>();
}

Map<String, String> _systemOnly() {
  final env = <String, String>{};
  for (final name in ['SystemRoot', 'WINDIR', 'PATH', 'PATHEXT', 'COMSPEC', 'SystemDrive']) {
    final value = Platform.environment[name];
    if (value != null && value.isNotEmpty) env[name] = value;
  }
  return env;
}

/// A home, a configuration and a PATH that are this test's, never the person's.
Map<String, String> _sandbox(Directory root, Directory home, File config) {
  final systemRoot = Platform.environment['SystemRoot'] ?? r'C:\Windows';
  final sep = Platform.isWindows ? ';' : ':';
  final path = Platform.isWindows
      ? ['$systemRoot\\System32', systemRoot].join(sep)
      : ['/usr/bin', '/bin'].join(sep);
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
