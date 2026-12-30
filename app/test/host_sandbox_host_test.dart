// The isolation fixture shared by every app test against a real host: verifies its PATH, program settings, vendor homes,
// Store folder and refusing loopback proxy, fails when an installed agent on this computer is found from inside it (both as
// a child `canoa serve` process and in-process through `canoa_ffi`), and checks that every real-host test in `app/test` and
// `app/integration_test` uses the fixture.
@TestOn('vm')
@Timeout(Duration(minutes: 3))
library;

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/desktop/host_supervisor.dart';
import 'package:canoa/desktop/host_tool.dart';
import 'package:canoa/desktop/host_tool_io.dart';
import 'package:canoa_native/canoa_native.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/examples.dart';
import 'fixtures/host_sandbox.dart';
import 'fixtures/own_environment.dart';

final String? _hostBinary = switch (Platform.environment['CANOA_TEST_HOST']) {
  final String path when path.isNotEmpty => File(path).absolute.path,
  _ => null,
};
final String? _library = switch (Platform.environment['CANOA_TEST_LIBRARY']) {
  final String path when path.isNotEmpty => File(path).absolute.path,
  _ => null,
};

/// Collects every `HostListening` line printed by a child `canoa serve` of the programs found on this computer, before `ready`.
Future<List<HostListening>> _serveLocalSources(HostSandbox sandbox, File config) async {
  final process = await sandbox.startProcess(
    _hostBinary!,
    ['serve', '--allow-empty', '--local-sources', '--config', config.path],
    config: config.path,
  );
  process.stderr.transform(utf8.decoder).listen(stderr.write);
  final listening = <HostListening>[];
  final ready = Completer<void>();
  process.stdout.transform(utf8.decoder).transform(const LineSplitter()).listen((line) {
    final parsed = HostListening.parse(line);
    if (parsed != null) listening.add(parsed);
    try {
      final decoded = jsonDecode(line);
      if (decoded is Map && decoded['ready'] == true && !ready.isCompleted) ready.complete();
    } on FormatException {
      // Ignore non-JSON lines.
    }
  });
  try {
    await ready.future.timeout(const Duration(seconds: 60));
    return listening;
  } finally {
    process.kill();
    await process.exitCode;
  }
}

void main() {
  test('the sandbox sets PATH, vendor homes, Store folder, program settings and a refusing proxy', () async {
    final sandbox = await HostSandbox.start(prefix: 'canoa-sandbox-unit-');
    try {
      final env = sandbox.environment();
      expect(env['HOME'], sandbox.homeDir);
      expect(env['USERPROFILE'], sandbox.homeDir);
      expect(env['LOCALAPPDATA'], sandbox.dataDir);
      expect(env['XDG_DATA_HOME'], sandbox.dataDir);
      expect(env['CLAUDE_CONFIG_DIR'], sandbox.claudeDir);
      expect(env['CODEX_HOME'], sandbox.codexDir);
      expect(env['PI_CODING_AGENT_DIR'], sandbox.piDir);
      expect(env['GROK_HOME'], sandbox.grokDir);
      expect(env['CANOA_INSTALLED_DIR'], sandbox.installedDir);
      expect(env['CANOA_CREDENTIAL_STORE'], 'memory');
      expect(env['CANOA_TEST_PROCESS'], '1');
      expect(env['HTTP_PROXY'], sandbox.proxyUrl);
      expect(env['HTTPS_PROXY'], sandbox.proxyUrl);
      expect(env['ALL_PROXY'], sandbox.proxyUrl);
      expect(env['NO_PROXY'], contains('127.0.0.1'));
      expect(env['PATH']!.split(Platform.isWindows ? ';' : ':').first, sandbox.binDir);
      for (final forbidden in [
        'COQUI_ACP_CLAUDE_EXECUTABLE',
        'COQUI_ACP_CODEX_EXECUTABLE',
        'CLAUDE_CODE_EXECUTABLE',
        'ANTHROPIC_API_KEY',
        'OPENAI_API_KEY',
      ]) {
        expect(env.containsKey(forbidden), isFalse, reason: '$forbidden must not leak');
      }

      // An outbound dial through the proxy gets 403 and is recorded.
      final uri = Uri.parse(sandbox.proxyUrl);
      final socket = await Socket.connect(uri.host, uri.port);
      socket.write('CONNECT api.anthropic.com:443 HTTP/1.1\r\nHost: api.anthropic.com:443\r\n\r\n');
      await socket.flush();
      final response = utf8.decode(await socket.fold<List<int>>(<int>[], (all, chunk) => all..addAll(chunk)));
      expect(response, startsWith('HTTP/1.1 403'));
      expect(sandbox.dials, contains('CONNECT api.anthropic.com:443 HTTP/1.1'));
    } finally {
      await expectLater(sandbox.close(), throwsStateError, reason: 'closing fails when a dial was caught');
    }
  });

  test('in-process sandbox strips executable overrides and restores the process environment on close', () async {
    final before = setProcessEnvironment({'COQUI_ACP_CLAUDE_EXECUTABLE': '/fake/claude'});
    try {
      expect(ownVariables()['COQUI_ACP_CLAUDE_EXECUTABLE'], '/fake/claude');
      final sandbox = await HostSandbox.start(prefix: 'canoa-sandbox-proc-', inProcess: true);
      try {
        final vars = ownVariables();
        expect(vars.containsKey('COQUI_ACP_CLAUDE_EXECUTABLE'), isFalse);
        expect(vars['CLAUDE_CONFIG_DIR'], sandbox.claudeDir);
        expect(vars['CODEX_HOME'], sandbox.codexDir);
        expect(vars['LOCALAPPDATA'], sandbox.dataDir);
        expect(vars['XDG_DATA_HOME'], sandbox.dataDir);
        expect(vars['HTTPS_PROXY'], sandbox.proxyUrl);
        expect(vars['CANOA_TEST_PROCESS'], '1');
      } finally {
        await sandbox.close();
      }
      expect(ownVariables()['COQUI_ACP_CLAUDE_EXECUTABLE'], '/fake/claude');
    } finally {
      restoreProcessEnvironment(before);
    }
  });

  test('every real-host test in app/test and app/integration_test uses the isolation fixture', () {
    const allowedWithoutSandbox = {
      // Checks exported C symbols and FormModel only; starts no host.
      'guatiao_library_test.dart',
      // Opt-in paid real-agent turn (runs only when CANOA_TEST_REAL_TURN is set).
      'real_turn_test.dart',
    };
    final unisolated = <String>[];
    for (final folder in ['test', 'integration_test']) {
      for (final file in Directory(folder).listSync().whereType<File>()) {
        final name = file.uri.pathSegments.last;
        if (!name.endsWith('_test.dart') || allowedWithoutSandbox.contains(name)) continue;
        final text = file.readAsStringSync();
        if (!text.contains('CANOA_TEST_HOST') && !text.contains('CANOA_TEST_LIBRARY')) continue;
        final usesFixture =
            text.contains('host_sandbox.dart') ||
            text.contains('served_process.dart') ||
            text.contains('embedded_host.dart');
        if (!usesFixture) unisolated.add('$folder/$name');
      }
    }
    expect(unisolated, isEmpty, reason: 'real-host tests missing HostSandbox: $unisolated');
  });

  test(
    'a child canoa serve inside the sandbox finds no agent installed on this computer, and finds a stand-in placed inside it',
    () async {
      final sandbox = await HostSandbox.start(prefix: 'canoa-sandbox-host-');
      try {
        final config = File('${sandbox.root}/canoa.cfg')..writeAsStringSync(const CanoaConfig().encode());
        final listening = await _serveLocalSources(sandbox, config);
        final local = listening.where((entry) => entry.local).toList();
        expect(local, isNotEmpty, reason: 'the host lists its built-in sources');
        final found = [for (final entry in local) if (entry.missing.isEmpty) entry.name];
        expect(found, isEmpty, reason: 'an installed agent was found from inside the sandbox: $found');

        // Control: placing a stand-in inside the sandbox's own bin folder is detected by the same check.
        final standin = exampleBinary('harness_standin');
        if (standin != null) {
          sandbox.placeStandin('claude', standin);
          final after = await _serveLocalSources(sandbox, config);
          final foundAfter = [for (final entry in after) if (entry.local && entry.missing.isEmpty) entry.name];
          expect(foundAfter, contains('Claude'), reason: 'the check detects an agent that is actually found');
        }
      } finally {
        await sandbox.close();
      }
    },
    skip: _hostBinary == null ? 'CANOA_TEST_HOST names a built canoa' : null,
  );

  test(
    'the in-process host library inside the sandbox finds no agent installed on this computer',
    () async {
      // Even if a harness executable variable was set beforehand, the sandbox strips it.
      final injected = setProcessEnvironment({'COQUI_ACP_CLAUDE_EXECUTABLE': _hostBinary!});
      final sandbox = await HostSandbox.start(prefix: 'canoa-sandbox-lib-', inProcess: true);
      final supervisor = HostSupervisor(
        LibraryHostTool(
          CanoaNative.open(path: _library),
          home: sandbox.peerHome,
          program: _hostBinary,
        ),
      );
      try {
        final cfg = File('${sandbox.root}/canoa.cfg')..writeAsStringSync(const CanoaConfig().encode());
        await supervisor.apply(configPath: cfg.path);
        final deadline = DateTime.now().add(const Duration(seconds: 30));
        while (supervisor.phase != HostPhase.idle && supervisor.phase != HostPhase.running) {
          if (DateTime.now().isAfter(deadline)) fail('the host did not start: ${supervisor.problem} ${supervisor.log}');
          await Future<void>.delayed(const Duration(milliseconds: 20));
        }
        final local = supervisor.listening.where((entry) => entry.local).toList();
        expect(local, isNotEmpty, reason: 'the library host lists its built-in sources');
        final found = [for (final entry in local) if (entry.missing.isEmpty) entry.name];
        expect(found, isEmpty, reason: 'an installed agent was found from inside the in-process sandbox: $found');
      } finally {
        await supervisor.stop();
        await sandbox.close();
        restoreProcessEnvironment(injected);
      }
    },
    skip: _library == null || _hostBinary == null
        ? 'CANOA_TEST_LIBRARY and CANOA_TEST_HOST name a built canoa_ffi and canoa'
        : null,
  );
}
