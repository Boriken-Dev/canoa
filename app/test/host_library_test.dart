// The host as a library in this process, through the app's own code. CANOA_TEST_LIBRARY names a built canoa_ffi library;
// CANOA_TEST_HOST a built canoa, which stands for what runs the host's own commands, since this test's process is not the app
// and has no entry for them. Without CANOA_TEST_LIBRARY these tests are skipped. It also holds the C ABI's one table of
// statuses to the Rust one, which needs nothing built.
//
// Every wait here is for something that happens, and a test runs many programs, each slow to start on a busy machine: the
// limits only end what never comes.
@Timeout(Duration(minutes: 20))
library;

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:canoa/acp/client.dart';
import 'package:canoa/session_store.dart';
import 'package:coqui_acp/secret.dart';
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/ledger/host_ledger_backend.dart';
import 'package:canoa/brand.dart';
import 'package:canoa/desktop/child_flag.dart';
import 'package:canoa/desktop/host_control.dart';
import 'package:canoa/worktree/host.dart';
import 'package:canoa/worktree/worktree.dart';
import 'package:canoa/desktop/host_supervisor.dart';
import 'package:canoa/desktop/host_tool.dart';
import 'package:canoa/desktop/host_tool_io.dart';
import 'package:canoa_native/canoa_native.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/examples.dart';

final String? _library = switch (Platform.environment['CANOA_TEST_LIBRARY']) {
  final String path when path.isNotEmpty => File(path).absolute.path,
  _ => null,
};
final String? _host = switch (Platform.environment['CANOA_TEST_HOST']) {
  final String path when path.isNotEmpty => File(path).absolute.path,
  _ => null,
};

const _wait = Duration(minutes: 3);

Future<void> _until(bool Function() done, String what) async {
  final deadline = DateTime.now().add(_wait);
  while (!done()) {
    if (DateTime.now().isAfter(deadline)) fail('timed out waiting for $what');
    await Future<void>.delayed(const Duration(milliseconds: 20));
  }
}

void main() {
  test('the statuses, the ABI version and the child flag are the ones the library names', () {
    final exports = File('../crates/canoa-ffi/src/exports.rs').readAsStringSync();
    int constant(String name) => int.parse(RegExp('pub const $name: [iu]32 = (\\d+);').firstMatch(exports)!.group(1)!);
    expect(constant('STATUS_OK'), statusOk);
    expect(constant('STATUS_BAD_ARGUMENT'), statusBadArgument);
    expect(constant('STATUS_UNKNOWN_JOB'), statusUnknownJob);
    expect(constant('STATUS_FAILED'), statusFailed);
    expect(constant('STATUS_PANIC'), statusPanic);
    expect(constant('STATUS_UNKNOWN_LINK'), statusUnknownLink);
    expect(constant('STATUS_NO_ENTRY'), statusNoEntry);
    expect(constant('STATUS_BUSY'), statusBusy);
    expect(constant('STATUS_ENDED'), statusEnded);
    expect(constant('STATUS_UNKNOWN_PEER'), statusUnknownPeer);
    expect(constant('STATUS_REFUSED'), statusRefused);
    expect(constant('ABI_VERSION'), canoaAbiVersion);
    final jobs = File('../crates/canoa-ffi/src/jobs.rs').readAsStringSync();
    expect(jobs, contains('pub const CHILD_FLAG: &str = canoa::brand::CHILD_FLAG;'));
    final brand = File('../crates/canoa/src/brand.rs').readAsStringSync();
    expect(brand, contains('concat!("--", env!("CANOA_BRAND_PROGRAM"), "-child")'));
    expect(canoaChildFlag, '--${Brand.program}-child');
    for (final entry in ['native/windows/child_entry.cpp', 'native/linux/child_entry.cc']) {
      expect(File(entry).readAsStringSync(), contains('"$canoaChildFlag"'), reason: entry);
    }
  });

  final skip = _library == null ? 'CANOA_TEST_LIBRARY names a built canoa_ffi library' : null;

  group('in this process', skip: skip, () {
    late Directory dir;
    late String cfg;
    late CanoaNative native;
    late LibraryHostTool tool;
    final supervisors = <HostSupervisor>[];

    /// A supervisor of this test's host, which the test fails for if it gave up on one.
    HostSupervisor supervised() {
      final made = HostSupervisor(tool);
      supervisors.add(made);
      return made;
    }

    setUp(() async {
      dir = await Directory.systemTemp.createTemp('canoa-library');
      cfg = '${dir.path}${Platform.pathSeparator}canoa.cfg';
      await File(cfg).writeAsString(const CanoaConfig().encode());
      native = CanoaNative.open(path: _library);
      tool = LibraryHostTool(native, home: '${dir.path}/home', program: _host);
    });
    tearDown(() async {
      try {
        await dir.delete(recursive: true);
      } on FileSystemException {
        // Windows may still hold a file a moment after a stop.
      }
      final gaveUp = [for (final each in supervisors) each.gaveUp];
      supervisors.clear();
      expect(gaveUp, everyElement(0), reason: 'a host did not stop in time and was given up on');
    });

    test('with nothing to host it runs, says who it is, and stops', () async {
      final supervisor = supervised();
      await supervisor.apply(configPath: cfg);
      await _until(() => supervisor.phase == HostPhase.idle, 'the host to be up');
      expect(supervisor.peerId, isNotNull);
      expect(supervisor.pid, pid, reason: 'it runs in this process');
      await supervisor.stop();
      expect(supervisor.phase, HostPhase.stopped);
    });

    test('a second on the same home says who holds it and waits for a person', () async {
      final first = supervised();
      await first.apply(configPath: cfg);
      await _until(() => first.phase == HostPhase.idle, 'the first to be up');
      final second = supervised();
      await second.apply(configPath: cfg);
      await _until(() => second.phase == HostPhase.held, 'the second to refuse');
      expect(second.problem, contains('CanoaUI'));
      expect(second.problem, contains('$pid'));
      expect(first.phase, HostPhase.idle, reason: 'the first goes on');
      await first.stop();
      await second.restart();
      await _until(() => second.phase == HostPhase.idle, 'the second to start once told');
      await second.stop();
    });

    test('a standalone canoa serve and this host never fight over a home, whichever came first', () async {
      final supervisor = supervised();
      await supervisor.apply(configPath: cfg);
      await _until(() => supervisor.phase == HostPhase.idle, 'this host to be up');
      final environment = {'AGENTIC_PEER_HOME': '${dir.path}/home'};
      final refused = await Process.run(_host!, ['serve', '--allow-empty', '--config', cfg], environment: environment);
      expect(refused.exitCode, statusHeld, reason: '${refused.stderr}');
      expect(refused.stderr as String, contains('CanoaUI (process $pid)'));
      expect(refused.stdout as String, isEmpty, reason: 'it serves nothing');
      await supervisor.stop();

      final standalone = await Process.start(_host!, [
        'serve',
        '--allow-empty',
        '--until-stdin-closes',
        '--config',
        cfg,
      ], environment: environment);
      final said = standalone.stdout.transform(utf8.decoder).transform(const LineSplitter()).asBroadcastStream();
      standalone.stderr.listen((_) {});
      await said.firstWhere((line) => line.contains('"ready"')).timeout(_wait);
      await supervisor.restart();
      await _until(() => supervisor.phase == HostPhase.held, 'this host to refuse');
      expect(supervisor.problem, contains('canoa (process ${standalone.pid})'));

      // A holder that dies gives the home up, however it died.
      standalone.kill(ProcessSignal.sigkill);
      await standalone.exitCode;
      await supervisor.restart();
      await _until(() => supervisor.phase == HostPhase.idle, 'this host to take the home over');
      await supervisor.stop();
    }, skip: _host == null ? 'CANOA_TEST_HOST names a built canoa' : null);

    test('a session runs over a link into the host, with no socket and no pairing', () async {
      final agent = exampleBinary('stdio_agent');
      if (agent == null) fail(exampleMissing('stdio_agent')!);
      await File(cfg).writeAsString('[host.agents.fixture]\nprogram = ${jsonEncode(agent)}\nlisten = "127.0.0.1:0"\n');
      final supervisor = supervised();
      await supervisor.apply(configPath: cfg);
      await _until(() => supervisor.phase == HostPhase.running, 'the host to run');
      expect(() => supervisor.openLink('other'), throwsA(isA<HostCommandFailed>()));
      final link = supervisor.openLink('fixture');
      final client = VerifiedAgent.fromChild(
        label: 'fixture', messages: link.messages, send: link.send, close: link.close,
      );
      await client.initialize();
      final opened = await client.openSession(cwd: dir.path);
      final written = StringBuffer();
      final listening = client.updates.listen((update) => written.write(update.text ?? ''));
      await client.prompt(opened.id, 'hello');
      await Future<void>.delayed(const Duration(milliseconds: 100));
      await listening.cancel();
      expect(written.toString(), 'echo: hello');
      await client.close();
      // The host stopping ends a link still open.
      final second = supervisor.openLink('fixture');
      final ended = second.messages.drain<void>();
      await supervisor.stop();
      await ended.timeout(_wait);
      await expectLater(second.send('{}'), throwsStateError);
    });

    test('a message and its answer cross the link in a few milliseconds, with no timer to wait for', () async {
      final agent = exampleBinary('stdio_agent');
      if (agent == null) fail(exampleMissing('stdio_agent')!);
      await File(cfg).writeAsString('[host.agents.fixture]\nprogram = ${jsonEncode(agent)}\nlisten = "127.0.0.1:0"\n');
      final supervisor = supervised();
      await supervisor.apply(configPath: cfg);
      await _until(() => supervisor.phase == HostPhase.running, 'the host to run');
      expect(native.canNotify, isTrue, reason: 'a link that cannot be told falls back to polling, which this test is not for');
      final link = supervisor.openLink('fixture');
      final answers = <int, Completer<void>>{};
      final listening = link.messages.listen((message) {
        final id = (jsonDecode(message) as Map<String, Object?>)['id'];
        if (id is int) answers[id]?.complete();
      });
      Future<Duration> roundTrip(int id) async {
        final done = answers[id] = Completer<void>();
        final clock = Stopwatch()..start();
        await link.send(
          jsonEncode({
            'jsonrpc': '2.0',
            'id': id,
            'method': 'initialize',
            'params': {'protocolVersion': 1},
          }),
        );
        await done.future.timeout(_wait);
        return clock.elapsed;
      }

      // The first message starts the agent.
      await roundTrip(1);
      final times = <Duration>[for (var id = 2; id < 52; id++) await roundTrip(id)]..sort();
      final median = times[times.length ~/ 2];
      // ignore: avoid_print
      print('link round trip: median ${median.inMicroseconds / 1000} ms, worst ${times.last.inMicroseconds / 1000} ms');
      expect(median, lessThan(const Duration(milliseconds: 5)));
      await listening.cancel();
      await link.close();
      await supervisor.stop();
    });

    test('the scripted secret flow runs over the link to the library host: sealed by the link\'s secret, used once in an env, only the handle in the transcript', () async {
      final agent = exampleBinary('stdio_agent');
      if (agent == null) fail(exampleMissing('stdio_agent')!);
      await File(cfg).writeAsString('[host.agents.Scripted]\nprogram = ${jsonEncode(agent)}\nargs = ["--scripted", "--mcp-http", "--modes=default,bypassPermissions"]\nlisten = "127.0.0.1:0"\n');
      final supervisor = supervised();
      await supervisor.apply(configPath: cfg);
      await _until(() => supervisor.phase == HostPhase.running, 'the host to run');
      final link = supervisor.openLink('Scripted');
      final linkSecret = link as HostLinkSecret;
      final secret = linkSecret.takeLinkSecret();
      expect(secret, isNotNull, reason: 'the library gives the secret its host minted');
      expect(secret!.length, 32);
      expect(secret.any((byte) => byte != 0), isTrue);
      expect(linkSecret.takeLinkSecret(), isNull, reason: 'the link hands it over once');
      final store = SessionStore();
      final client = VerifiedAgent.fromChild(
        label: 'Scripted', messages: link.messages, send: link.send, close: link.close,
        decider: store.askPermission, elicitor: store.askQuestion, secrets: store, linkSecrets: await linkSecretIdentity(secret),
      );
      await client.initialize();
      final opened = await client.openSession(cwd: dir.path);
      final session = store.addProviderSession(title: 'Deploy', agent: 'Scripted', peerId: client.peerId, remoteSessionId: opened.id);
      store.attachVerifiedClient(session.id, client, record: false);
      final said = StringBuffer();
      final listening = client.updates.listen((update) => said.write(update.text ?? ''));
      const password = 'Tr0ub4dor.3/x+y=?qZ_9';
      const schema = '{"type":"object","properties":{"user":{"type":"string"},"password":{"type":"string","writeOnly":true}},"required":["user","password"]}';

      final asking = client.prompt(opened.id, 'Secret secret_request ${jsonEncode({'message': 'Registry login', 'schema': schema})}');
      await _until(() => session.pendingSecrets.isNotEmpty, 'the host to ask the app');
      final prompt = session.pendingSecrets.single as SecretRequestPrompt;
      final environment = store.secretEnvironment(prompt);
      final now = DateTime.now().millisecondsSinceEpoch ~/ 1000;
      final collector = await environment.verifier.collector(prompt.host, AcpSecretMethod.request, prompt.request.context, prompt.request.recipient, now);
      final sealed = {'password': await collector.seal('password', password)};
      const plain = '{"user":"ana"}';
      final auth = await collector.authenticate(environment.prover, plain, sealed, now);
      store.answerSecret(session, prompt, AcpSecretAccepted(plain, sealed, auth));
      await asking;
      final answer = jsonDecode(said.toString()) as Map<String, Object?>;
      expect(answer['status'], 'accepted', reason: said.toString());
      final handle = (answer['handles']! as Map)['password']! as String;
      expect(handle, startsWith('secret_'));
      expect(said.toString(), isNot(contains(password)));

      said.clear();
      final command = Platform.isWindows ? 'echo %REGISTRY_TOKEN%' : 'echo "\$REGISTRY_TOKEN"';
      final using = client.prompt(opened.id, 'Secret secret_use ${jsonEncode({'handle': handle, 'env': {'name': 'REGISTRY_TOKEN', 'command': command}})}');
      await _until(() => session.pendingPermissions.isNotEmpty, 'the host to put the use to the person');
      store.answerPermission(session, allow: true);
      await using;
      final ran = jsonDecode(said.toString()) as Map<String, Object?>;
      expect(ran['status'], 'exited', reason: said.toString());
      expect((ran['stdout']! as String), contains(handle), reason: 'what the command printed came back as the handle');
      expect(said.toString(), isNot(contains(password)));
      expect(session.messages.map((message) => message.text).join('\n'), isNot(contains(password)));
      await listening.cancel();
      await client.close();
      await supervisor.stop();
    });

    test('the session list is kept by the host over its control channel, and is there when the host starts again', () async {
      final supervisor = supervised();
      await supervisor.apply(configPath: cfg);
      await _until(() => supervisor.phase == HostPhase.idle, 'the host to be up');
      final backend = HostLedgerBackend(supervisor);
      expect(await backend.read(), isNull, reason: 'nothing kept yet');
      Map<String, Object?> session(String id, String title) => {'peerId': 'local:Claude', 'sessionId': id, 'title': title};
      final document = jsonEncode({
        'version': 1,
        'sessions': [session('b', 'Newest'), session('a', 'Oldest')],
        'sources': {'Claude': {'seen': 1}},
      });
      await backend.write(document);
      expect(jsonDecode((await backend.read())!), jsonDecode(document), reason: 'the same list, in the same order');

      // Only what changed is sent, and what the list dropped goes from the host too.
      await backend.write(jsonEncode({'version': 1, 'sessions': [session('b', 'Renamed')]}));
      final after = jsonDecode((await backend.read())!) as Map<String, dynamic>;
      expect([for (final each in after['sessions'] as List) (each as Map)['title']], ['Renamed']);
      expect(after.containsKey('sources'), isFalse);

      // The host ending takes its link; the list is its own, in its home, for the next one to read.
      await supervisor.stop();
      final again = supervised();
      await again.apply(configPath: cfg);
      await _until(() => again.phase == HostPhase.idle, 'the host to be up again');
      final reopened = HostLedgerBackend(again);
      expect(jsonDecode((await reopened.read())!), after);
      await again.stop();
    });

    test('a worktree is made, read and removed by the host over its control channel, anywhere the person points', () async {
      final git = Process.runSync('git', ['--version']);
      if (git.exitCode != 0) return;
      final repo = Directory('${dir.path}/proj')..createSync();
      void run(List<String> args) {
        final done = Process.runSync('git', ['-C', repo.path, '-c', 'user.name=Canoa Test', '-c', 'user.email=test@canoa.invalid', ...args]);
        expect(done.exitCode, 0, reason: '${done.stderr}');
      }

      run(['init', '-q']);
      run(['commit', '-q', '--allow-empty', '-m', 'first']);
      final supervisor = supervised();
      await supervisor.apply(configPath: cfg);
      await _until(() => supervisor.phase == HostPhase.idle, 'the host to be up');
      final worktrees = controlWorktrees(supervisedHostControl(supervisor));
      final made = await worktrees.create(repo.path, 'canoa/control-a1b2c3');
      expect(Directory(made.path).existsSync(), isTrue);
      final state = await worktrees.status(made);
      expect((state.exists, state.changed, state.commits), (true, 0, 0));
      await expectLater(worktrees.create(repo.path, 'main'), throwsA(isA<WorktreeFailure>()));
      final removed = await worktrees.remove(made);
      expect(removed.branchKept, isFalse);
      expect(Directory(made.path).existsSync(), isFalse);
      await supervisor.stop();
    });

    // Dart's own process handling collects any child of this process that ends, the host's among them, while a Dart Process is
    // running; a host that waits on its own children then cannot read how they ended.
    test('worktrees are made, read and removed again and again while a Dart process runs beside the host', () async {
      if (Process.runSync('git', ['--version']).exitCode != 0) return;
      final repo = Directory('${dir.path}/proj')..createSync();
      void run(List<String> args) {
        final done = Process.runSync('git', ['-C', repo.path, '-c', 'user.name=Canoa Test', '-c', 'user.email=test@canoa.invalid', ...args]);
        expect(done.exitCode, 0, reason: '${done.stderr}');
      }

      run(['init', '-q']);
      run(['commit', '-q', '--allow-empty', '-m', 'first']);
      final idle = Platform.isWindows
          ? await Process.start('ping', ['-n', '120', '127.0.0.1'])
          : await Process.start('sleep', ['120']);
      idle.stdout.drain<void>();
      addTearDown(() async {
        idle.kill();
        await idle.exitCode;
      });
      final supervisor = supervised();
      await supervisor.apply(configPath: cfg);
      await _until(() => supervisor.phase == HostPhase.idle, 'the host to be up');
      final worktrees = controlWorktrees(supervisedHostControl(supervisor));
      for (var round = 0; round < 6; round++) {
        final made = await worktrees.create(repo.path, 'canoa/control-$round');
        expect(Directory(made.path).existsSync(), isTrue, reason: 'round $round');
        final state = await worktrees.status(made);
        expect((state.exists, state.changed, state.commits), (true, 0, 0));
        await worktrees.remove(made);
        expect(Directory(made.path).existsSync(), isFalse, reason: 'round $round');
        // A process of this app's own ends in between, as a session's git or a notifier's does.
        await Process.run(Platform.isWindows ? 'cmd' : 'true', Platform.isWindows ? ['/c', 'exit'] : []);
      }
      await supervisor.stop();
    });

    test('stopping a link ends its agent and what the agent started, and no other process, with a Dart process running', () async {
      final script = '${dir.path}/agent.sh';
      final started = '${dir.path}/started';
      await File(script).writeAsString('#!/bin/sh\nsleep 300 &\necho \$! > "$started"\nwait\n');
      expect(Process.runSync('chmod', ['+x', script]).exitCode, 0);
      await File(cfg).writeAsString('[host.agents.group]\nprogram = ${jsonEncode(script)}\nlisten = "127.0.0.1:0"\n');
      final bystander = await Process.start('sleep', ['300']);
      bystander.stdout.drain<void>();
      addTearDown(() async {
        bystander.kill();
        await bystander.exitCode;
      });
      final supervisor = supervised();
      await supervisor.apply(configPath: cfg);
      await _until(() => supervisor.phase == HostPhase.running, 'the host to run');
      final link = supervisor.openLink('group');
      link.messages.drain<void>();
      await link.send('{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1}}');
      await _until(() => File(started).existsSync() && File(started).readAsStringSync().trim().isNotEmpty, 'the agent to start its child');
      final child = int.parse(File(started).readAsStringSync().trim());
      bool alive(int pid) => Process.runSync('kill', ['-0', '$pid']).exitCode == 0;
      expect(alive(child), isTrue);
      await link.close();
      await _until(() => !alive(child), 'the agent\'s child to end with its group');
      expect(alive(bystander.pid), isTrue, reason: 'a process of this app\'s own is none of the host\'s to end');
      await supervisor.stop();
    }, skip: Platform.isWindows ? 'process groups are Unix\'s' : null);

    test('its other commands run too: keys, check, and pairing given up', () async {
      final supervisor = supervised();
      expect(await supervisor.keys(), isEmpty);
      expect(await supervisor.check(cfg), isNull);
      await File(cfg).writeAsString('[host.agents.x]\nprogram = 1\n');
      expect(await supervisor.check(cfg), isNotNull);
      await expectLater(supervisor.accept('not an id'), throwsA(isA<HostCommandFailed>()));
      final pairing = await supervisor.pair();
      expect(pairing.pin, hasLength(6));
      pairing.cancel();
      await expectLater(pairing.paired, throwsA(isA<HostCommandFailed>()));
    });

    test('a wrong canoa.cfg is a failed start, in its words', () async {
      await File(cfg).writeAsString('[host.agents.x]\nprogram = 1\n');
      final supervisor = supervised();
      await supervisor.apply(configPath: cfg);
      await _until(() => supervisor.phase == HostPhase.failed, 'the host to refuse it');
      expect(supervisor.problem, isNotNull);
      unawaited(supervisor.stop());
    });
  });

  test('a library that cannot be loaded is no host, and that is said', () {
    final said = <String>[];
    final tool = findHostToolIn(
      environment: const {},
      open: () => CanoaNative.open(path: 'no-such-library-anywhere'),
      log: said.add,
    );
    expect(tool, isNull);
    expect(said.single, contains('host library'));
  });

  test('the line that says a host is up is no entry, and a held home has the status canoa documents', () {
    expect(HostListening.parse('{"ready":true,"peer":"p","method":"noise"}'), isNull);
    final cli = File('../crates/canoa-host/src/cli.rs').readAsStringSync();
    expect(cli, contains('pub const STATUS_HELD: u8 = $statusHeld;'));
  });
}
