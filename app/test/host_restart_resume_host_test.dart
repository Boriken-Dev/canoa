// A host that restarts in the middle of a conversation: the app's session, kept by the host in its log, is attached again to the
// restarted host and shows what was said before, the turn that was running is lost and the conversation says so, and the
// conversation goes on. The host is the real `canoa`, an agent entry with `shared = true` (what the host's own sources are served
// as), stopped as its supervisor stops it and started again on the same home.
//
// CANOA_TEST_HOST names a built canoa, with its examples (stdio_agent) in examples/ beside it, as
// `cargo build -p canoa-host --bin canoa --examples` leaves them. Without it the test is skipped.
@Timeout(Duration(minutes: 2))
library;

import 'dart:convert';
import 'dart:io';

import 'package:canoa/acp/client.dart';
import 'package:canoa/acp/connect.dart';
import 'package:canoa/auth/peer_proof.dart';
import 'package:canoa/ledger/session_ledger.dart';
import 'package:canoa/session_store.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/host_sandbox.dart';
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

Future<void> _until(bool Function() done, String what) async {
  final limit = DateTime.now().add(const Duration(seconds: 30));
  while (!done()) {
    if (DateTime.now().isAfter(limit)) fail('timed out waiting for $what');
    await Future<void>.delayed(const Duration(milliseconds: 50));
  }
}

void main() {
  final skip = _hostBinary == null ? 'CANOA_TEST_HOST names a built canoa' : null;

  test('a conversation resumes from the host\'s log after the host restarts, and the turn that was running is lost', () async {
    final sandbox = await HostSandbox.start(prefix: 'canoa-restart-app-test');
    final dir = sandbox.dir;
    final config = File('${dir.path}/canoa.cfg');
    await config.writeAsString('''
[host.agents.keep]
program = ${jsonEncode(_example('stdio_agent'))}
args = ["--reopens"]
shared = true
''');
    Future<Process> start() async {
      final process = await sandbox.startProcess(
        _hostBinary!,
        ['serve', '--config', config.path, '--until-stdin-closes', if (_method case final method?) ...['--method', method]],
        config: config.path,
      );
      process.stderr.transform(utf8.decoder).listen(stderr.write);
      return process;
    }

    var process = await start();
    final bridge = await WebPeerBridge.start();
    final clients = <VerifiedAgent>[];
    final ledger = SessionLedger(MemoryLedgerBackend());
    final store = SessionStore(ledger: ledger);
    List<String> said(ChatSession session) => [
      for (final message in session.messages)
        if (message.role == MessageRole.user || message.role == MessageRole.agent) message.text,
    ];
    try {
      var served = (await readServeLines(process)).first;
      final method = PeerMethod.parse(served['method'] as String);
      Future<VerifiedAgent> connect() async {
        final client = await connectVerifiedAcp(
          chatEndpoints(webSocket: served['url'] as String),
          expectedPeerId: served['peer'] as String,
          verifyPeer: (channel, expected) => provePeer(bridge, channel, expected, method: method),
          decider: store.askPermission,
        );
        clients.add(client);
        return client;
      }

      // The key is turned away until the person accepts it on the host, which notes it only once it has been turned away.
      final id = await bridge.localId(method);
      var accepted = false;
      for (var tries = 0; tries < 40 && !accepted; tries++) {
        try {
          await (await connect()).close();
          accepted = true;
        } on Object {
          accepted = (await sandbox.runProcess(_hostBinary!, ['accept', id], config: config.path)).exitCode == 0;
          if (!accepted) await Future<void>.delayed(const Duration(milliseconds: 250));
        }
      }
      expect(accepted, isTrue);

      // A conversation of one turn, then a turn that is running: the agent asks, and nobody answers.
      final client = await connect();
      final opened = await client.openSession(cwd: dir.path);
      final session = store.addRemoteSession(
        title: 'Kept', agent: 'keep', peerId: client.peerId, remoteSessionId: opened.id, cwd: dir.path,
        endpoint: Uri.parse(served['url'] as String), place: SessionPlace.host, method: method.id,
      );
      store.attachVerifiedClient(session.id, client);
      await store.sendTextTo(session, 'one');
      await _until(() => said(session).contains('echo: one'), "the agent's answer");
      final running = store.sendTextTo(session, 'ask first');
      await _until(() => session.pendingPermissions.isNotEmpty, 'the turn to be running');

      // The host stops, as its supervisor stops it: the link ends under the running turn.
      await process.stdin.close();
      await process.exitCode.timeout(const Duration(seconds: 30));
      await running.timeout(const Duration(seconds: 5)).catchError((Object _) {});
      await _until(() => session.status == SessionStatus.disconnected, 'the session to see its link end');
      expect(session.keptByHost, isTrue, reason: 'the host had spoken for it, so it is attached again when the host is back');
      expect(session.turnLostWithLink, isTrue);

      // The host starts again on the same home, and what the app held is attached to it.
      process = await start();
      served = (await readServeLines(process)).first;
      final attach = store.keptToAttach();
      expect(attach.map((entry) => entry.sessionId), [opened.id]);
      final back = await connect();
      final again = await store.reopen(attach.single, back, attach: true, selecting: false, replayAll: true);
      expect(identical(again, session), isTrue, reason: 'attached again in place');
      expect(said(session), ['one', 'echo: one', 'ask first']);
      expect(
        session.messages.map((message) => message.text),
        contains(contains('that turn was lost')),
        reason: 'the person is told which turn went',
      );
      expect(session.turnLostWithLink, isFalse);
      expect(session.status, SessionStatus.connected);

      // And the conversation goes on, the agent started anew from what the host kept.
      await store.sendTextTo(session, 'two');
      await _until(() => said(session).contains('echo: two'), 'the next turn');
      expect(said(session), ['one', 'echo: one', 'ask first', 'two', 'echo: two']);

      // Closing the conversation here, which this app opened, ends it on the host: nothing of it is kept there.
      final logs = Directory('${sandbox.peerHome}/shared_sessions');
      expect(logs.existsSync() && logs.listSync().isNotEmpty, isTrue, reason: 'the host keeps its log');
      session.endsWithClose = true;
      await store.close(session);
      await _until(() => !logs.existsSync() || logs.listSync().isEmpty, 'the host to drop the log of the conversation closed');
    } finally {
      for (final client in clients) {
        await client.close().catchError((Object _) {});
      }
      bridge.kill();
      process.kill();
      await process.exitCode;
      await sandbox.close();
    }
  }, skip: skip);
}
