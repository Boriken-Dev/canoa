// Two app clients on one session the real `canoa` keeps for several clients (an agent entry with `shared = true`), each with a key of
// its own: the second joins with the conversation replayed, they see each other attached, what one says reaches the other, a
// permission request answered by one closes on the other, and one that comes back is replayed only what it missed.
//
// CANOA_TEST_HOST names a built canoa, with its examples (stdio_agent) in examples/ beside it, as
// `cargo build -p canoa-host --bin canoa --examples` leaves them. Without it the test is skipped.
@Timeout(Duration(minutes: 2))
library;

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:canoa/acp/client.dart';
import 'package:canoa/acp/connect.dart';
import 'package:canoa/auth/peer_proof.dart';
import 'package:canoa/ledger/session_ledger.dart';
import 'package:canoa/permissions/permission_rules.dart';
import 'package:canoa/session_store.dart';
import 'package:coqui_transport_web/coqui_transport_web.dart' show WebChannel, WebChannelKind;
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/serve_lines.dart';
import 'fixtures/web_peer_bridge.dart';

final String? _hostBinary = switch (Platform.environment['CANOA_TEST_HOST']) {
  final String path => File(path).absolute.path,
  null => null,
};
final String? _method = switch (Platform.environment['CANOA_TEST_METHOD']) {
  final String method when method.isNotEmpty => method,
  _ => null,
};

String _example(String name) {
  final examples = File(_hostBinary!).parent.uri.resolve('examples/').toFilePath();
  return '$examples${Platform.isWindows ? '$name.exe' : name}';
}

/// One app: its key, its conversation list and what it shows.
final class _App {
  _App(this.bridge) : ledger = SessionLedger(MemoryLedgerBackend()) {
    store = SessionStore(ledger: ledger, rules: rules)..pathsOnHost = (_) => true;
  }

  final WebPeerBridge bridge;
  final SessionLedger ledger;
  final rules = PermissionRules(MemoryLedgerBackend(), real: (path) => path);
  late final SessionStore store;

  List<String> said(ChatSession session) => [
    for (final message in session.messages)
      if (message.role == MessageRole.user || message.role == MessageRole.agent) message.text,
  ];
}

/// Cuts a real connection after the host accepted its answer, before the app can see the confirmation.
final class _CutAfterAnswer implements WebChannel {
  _CutAfterAnswer(this.link);

  final WebChannel link;
  bool _sent = false;

  @override
  WebChannelKind get kind => link.kind;

  @override
  Stream<String> get messages => link.messages.where((message) {
    if (!_sent) return true;
    if (message.contains(answeredMethod)) unawaited(close());
    return false;
  });

  @override
  Future<void> send(String message) {
    if (message.contains(answerClaimKey)) _sent = true;
    return link.send(message);
  }

  @override
  Future<void> close() => link.close();
}

Future<void> _until(bool Function() done, String what) async {
  final limit = DateTime.now().add(const Duration(seconds: 30));
  while (!done()) {
    if (DateTime.now().isAfter(limit)) fail('timed out waiting for $what');
    await Future<void>.delayed(const Duration(milliseconds: 50));
  }
}

void main() {
  final skip = _hostBinary == null ? 'CANOA_TEST_HOST names a built canoa' : null;

  test('two app clients take part in one shared session of the real host', () async {
    final dir = await Directory.systemTemp.createTemp('canoa-shared-app-test');
    final config = File('${dir.path}/canoa.cfg');
    await config.writeAsString('''
[host.agents.keep]
program = ${jsonEncode(_example('stdio_agent'))}
args = ["--scripted", "--modes=default"]
shared = true
''');
    final process = await Process.start(
      _hostBinary!,
      ['serve', '--config', config.path, if (_method case final method?) ...['--method', method]],
      environment: {'AGENTIC_PEER_HOME': '${dir.path}/home', 'CANOA_CONFIG': config.path},
    );
    process.stderr.transform(utf8.decoder).listen(stderr.write);
    final bridges = <WebPeerBridge>[];
    final clients = <VerifiedAgent>[];
    try {
      final served = (await readServeLines(process)).first;
      final url = served['url'] as String, peer = served['peer'] as String;
      final method = PeerMethod.parse(served['method'] as String);
      final one = _App(await WebPeerBridge.start()), two = _App(await WebPeerBridge.start());
      bridges.addAll([one.bridge, two.bridge]);

      Future<VerifiedAgent> connect(_App app, {bool cutAfterAnswer = false}) async {
        final client = await connectVerifiedAcp(
          chatEndpoints(webSocket: url),
          expectedPeerId: peer,
          verifyPeer: (channel, expected) async {
            final proven = await provePeer(app.bridge, channel, expected, method: method);
            if (!cutAfterAnswer) return proven;
            return VerifiedPeer(proven.peerId, _CutAfterAnswer(proven.channel), noise: proven.noise);
          },
          decider: app.store.askPermission,
        );
        clients.add(client);
        return client;
      }

      Future<ProcessResult> command(List<String> args) =>
          Process.run(_hostBinary!, args, environment: {'AGENTIC_PEER_HOME': '${dir.path}/home', 'CANOA_CONFIG': config.path});

      // Each key is turned away until the person accepts it on the host, which notes it only once it has been turned away.
      for (final app in [one, two]) {
        final id = await app.bridge.localId(method);
        var accepted = false;
        for (var tries = 0; tries < 40 && !accepted; tries++) {
          try {
            await (await connect(app)).close();
            accepted = true;
          } on Object {
            accepted = (await command(['accept', id])).exitCode == 0;
            if (!accepted) await Future<void>.delayed(const Duration(milliseconds: 250));
          }
        }
        expect(accepted, isTrue, reason: 'the host lists ${(await command(['peers', '--format', 'json'])).stdout}');
      }

      // The first opens a session and says something in it.
      final clientOne = await connect(one);
      final opened = await clientOne.openSession(cwd: dir.path);
      final remote = opened.id;
      final sessionOne = one.store.addProviderSession(
        title: 'Shared', agent: 'keep', peerId: clientOne.peerId, remoteSessionId: remote, cwd: dir.path,
      );
      one.store.attachVerifiedClient(sessionOne.id, clientOne);
      one.store.applyOpened(sessionOne, opened);
      await one.store.sendTextTo(sessionOne, 'Say echo: one');
      await _until(() => one.said(sessionOne).contains('echo: one'), "the agent's answer");

      // The second joins it from its own list, and is replayed all of it.
      final clientTwo = await connect(two);
      final entryTwo = two.ledger.record(
        peerId: clientTwo.peerId, sessionId: remote, entry: 'keep', place: SessionPlace.host, reopenBy: 'session/resume', cwd: dir.path,
        title: 'Shared',
      )!;
      final sessionTwo = await two.store.reopen(entryTwo, clientTwo, attach: true);
      expect(two.said(sessionTwo), ['Say echo: one', 'echo: one']);
      expect(entryTwo.cursor, isNotNull, reason: 'it keeps where in the host\'s log it is');

      // Each sees the other attached, and not itself.
      await _until(() => sessionOne.others.length == 1 && sessionTwo.others.length == 1, 'each to see the other');
      expect(sessionOne.others.single.id, isNot(sessionTwo.others.single.id));

      // What one says reaches the other as it happens.
      await two.store.sendTextTo(sessionTwo, 'Say echo: two');
      await _until(() => one.said(sessionOne).contains('echo: two'), "the second's turn to reach the first");
      expect(one.said(sessionOne), ['Say echo: one', 'echo: one', 'Say echo: two', 'echo: two']);

      // A permission request goes to both, and the one answered by the second closes on the first.
      final asking = one.store.sendTextTo(sessionOne, 'Permission');
      await _until(() => sessionOne.pendingPermissions.isNotEmpty && sessionTwo.pendingPermissions.isNotEmpty, 'the request on both');
      final call = sessionTwo.pendingPermissions.single.toolCallId!;
      final device = answerDevice;
      answerDevice = const AnswerDevice('browser', 'Edge');
      addTearDown(() => answerDevice = device);
      two.store.answerPermission(sessionTwo, allow: true);
      await _until(() => sessionOne.pendingPermissions.isEmpty, 'the request to close on the first');
      await asking;
      await _until(() => one.said(sessionOne).contains('allowed'), 'the turn to go on');
      await _until(() => sessionOne.answers[call]?.name == 'Edge', 'the host record on the other client');
      final answer = sessionOne.answers[call]!;
      expect((answer.how, answer.device, answer.kind, answer.optionId), ('person', 'browser', 'allow_once', 'yes'));
      expect(answer.at, isNotNull);
      expect(sessionOne.answeredHere, isNot(contains(call)));
      expect(sessionTwo.answeredHere, contains(call));

      // The second's link ends; what is said meanwhile is replayed to it when it comes back, and nothing it had is repeated.
      await _until(() => two.said(sessionTwo).contains('allowed'), 'the second to see the turn end');
      final before = two.said(sessionTwo);
      await clientTwo.close();
      await one.store.sendTextTo(sessionOne, 'Say echo: three');
      final back = await connect(two);
      final again = await two.store.reopen(entryTwo, back, attach: true);
      expect(identical(again, sessionTwo), isTrue);
      expect(two.said(sessionTwo), [...before, 'Say echo: three', 'echo: three']);

      // A reload starts with a fresh transcript and gets the record as well as the tool step from the host.
      await back.close();
      final reloaded = _App(two.bridge);
      addTearDown(reloaded.store.dispose);
      final afterReload = await connect(reloaded);
      final saved = reloaded.ledger.record(
        peerId: peer, sessionId: remote, entry: 'keep', place: SessionPlace.host, reopenBy: 'session/resume', cwd: dir.path,
      )!;
      final restored = await reloaded.store.reopen(saved, afterReload, attach: true);
      await _until(() => restored.answers.containsKey(call), 'the reloaded answer');
      expect(restored.answers[call], answer);

      final interrupted = one.store.sendTextTo(sessionOne, 'Permission');
      await _until(() => restored.pendingPermissions.isNotEmpty, 'the next request on the reloaded client');
      await afterReload.close();
      await _until(() => restored.ending?.kind == EndingKind.lostBefore, 'the request to close on disconnect');
      expect(restored.pendingPermissions, isEmpty);
      expect(sessionOne.pendingPermissions, hasLength(1));
      one.store.answerPermission(sessionOne, allow: true);
      await interrupted;

      final cut = await connect(reloaded, cutAfterAnswer: true);
      await reloaded.store.reopen(saved, cut, attach: true, replayAll: true);
      final afterSend = one.store.sendTextTo(sessionOne, 'Rename');
      await _until(() => restored.pendingPermissions.isNotEmpty, 'the permission to send before the cut');
      final cutCall = restored.pendingPermissions.single.toolCallId!;
      reloaded.store.answerPermission(restored, allow: true);
      await _until(() => restored.ending?.kind == EndingKind.lostSent, 'the unconfirmed answer after disconnect');
      await afterSend;
      await _until(() => sessionOne.answers[cutCall]?.kind == 'allow_once', 'the host to confirm on the other client');
      final recovered = await connect(reloaded);
      await reloaded.store.reopen(saved, recovered, attach: true, replayAll: true);
      await _until(() => restored.answers[cutCall]?.kind == 'allow_once', 'the confirmed answer on reconnect');
      expect(restored.ending, isNull);

      expect(one.rules.add(
        source: SessionStore.ruleSource(sessionOne), peer: peer, folder: dir.path,
        kind: 'execute', type: RuleType.command, value: 'node --test',
      ), isNotNull);
      final covered = one.store.sendTextTo(sessionOne, 'It fails');
      await _until(() => sessionOne.pendingPermissions.any((p) => p.toolCallId == 'fix'), 'the edit ask before the command');
      one.store.answerPermission(sessionOne, allow: true);
      await _until(() => restored.answers['tests']?.how == 'rule', "the other window to see the rule's answer");
      await covered;
      expect(restored.answers['tests']?.kind, 'allow_once');
      expect(restored.answers['tests']?.rule, isNotEmpty);

      await one.store.sendTextTo(sessionOne, 'PermissionLeft');
      await _until(() => sessionOne.ending?.kind == EndingKind.withdrawn, 'the ask to be withdrawn on turn end');
      expect(sessionOne.pendingPermissions, isEmpty);
    } finally {
      for (final client in clients) {
        await client.close().catchError((Object _) {});
      }
      for (final bridge in bridges) {
        bridge.kill();
      }
      process.kill();
      await process.exitCode;
      await dir.delete(recursive: true);
    }
  }, skip: skip);

  test('an ACP peer that does not announce dev.boriken.canoa/answers is sent no answer note', () async {
    final dir = await Directory.systemTemp.createTemp('canoa-plain-acp-test');
    final agent = await Process.start(_example('stdio_agent'), ['--scripted']);
    final sent = <String>[];
    final store = SessionStore();
    final previous = answerDevice;
    answerDevice = const AnswerDevice('browser', 'Edge');
    try {
      final client = VerifiedAgent.fromChild(
        label: 'plain',
        messages: agent.stdout.transform(utf8.decoder).transform(const LineSplitter()),
        send: (line) async {
          sent.add(line);
          agent.stdin.writeln(line);
        },
        close: () async {
          await agent.stdin.close();
        },
        decider: store.askPermission,
      );
      await client.initialize();
      final opened = await client.openSession(cwd: dir.path);
      final session = store.addProviderSession(
        title: 'Plain', agent: 'plain', peerId: client.peerId, remoteSessionId: opened.id, cwd: dir.path,
      );
      store.attachVerifiedClient(session.id, client);

      final asking = store.sendTextTo(session, 'Permission');
      await _until(() => session.pendingPermissions.isNotEmpty, 'the plain agent to ask');
      store.answerPermission(session, allow: true);
      await asking;
      await _until(() => session.messages.any((m) => m.text == 'allowed'), 'the plain agent to go on');

      final answer = sent.firstWhere((line) => line.contains('"outcome"'));
      expect(answer, isNot(contains(answerClaimKey)));
      expect(answer, isNot(contains(answeredKey)));
      await client.close();
    } finally {
      answerDevice = previous;
      store.dispose();
      agent.kill();
      await agent.exitCode;
      await dir.delete(recursive: true);
    }
  }, skip: skip);
}
