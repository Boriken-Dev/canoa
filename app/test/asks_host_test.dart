// "For you" against the real host: the scripted agent leaves an ask through the host's own tool server and goes on, two windows
// read it and answer at once, and the answer reaches the idle agent in a turn the app marks with its ask. Everything the host
// writes is in a folder of this test, with a home, a data folder and vendor login folders of its own.
//
// CANOA_TEST_HOST names a built canoa, with its examples (stdio_agent, web_peer) in examples/ beside it, as
// `cargo build -p canoa-host --bin canoa --examples` leaves them; CANOA_TEST_METHOD (`noise` or `webcrypto`) is the method the host
// proves by, `noise` unless set. Without CANOA_TEST_HOST the test is skipped.
@Timeout(Duration(minutes: 3))
library;

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:canoa/acp/client.dart';
import 'package:canoa/acp/connect.dart';
import 'package:canoa/acp/served_host.dart';
import 'package:canoa/auth/peer_proof.dart';
import 'package:canoa/desktop/host_tool_io.dart' show freeLoopbackPort;
import 'package:canoa/ledger/session_ledger.dart';
import 'package:canoa/served/served_control.dart';
import 'package:canoa/session_store.dart';
import 'package:canoa_client/asks/ask.dart';
import 'package:canoa_client/asks/asks_host.dart';
import 'package:canoa_client/asks/asks_model.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/examples.dart';
import 'fixtures/served_process.dart';
import 'fixtures/web_peer_bridge.dart';

final String? _hostBinary = switch (Platform.environment['CANOA_TEST_HOST']) {
  final String path when path.isNotEmpty => File(path).absolute.path,
  _ => null,
};

Future<void> _until(bool Function() done, String what) async {
  final limit = DateTime.now().add(const Duration(seconds: 30));
  while (!done()) {
    if (DateTime.now().isAfter(limit)) fail('timed out waiting for $what');
    await Future<void>.delayed(const Duration(milliseconds: 50));
  }
}

void main() {
  final skip = _hostBinary == null ? 'CANOA_TEST_HOST names a built canoa' : exampleMissing('web_peer') ?? exampleMissing('stdio_agent');

  test('an ask the agent leaves is read, answered by one of two windows, and given to the agent with no prompt', skip: skip, () async {
    final dir = await Directory.systemTemp.createTemp('canoa-asks-app-');
    final root = dir.path.replaceAll(r'\', '/');
    for (final folder in ['host/cfg', 'host/home', 'host/data', 'host/bin', 'host/claude', 'host/codex', 'host/pi', 'work']) {
      Directory('$root/$folder').createSync(recursive: true);
    }
    final method = PeerMethod.parse(Platform.environment['CANOA_TEST_METHOD'] ?? 'noise');
    final browser = await WebPeerBridge.start();
    Future<VerifiedPeer> prove(channel, expected) => provePeer(browser, channel, expected, method: method);
    final browserId = await browser.localId(method);
    final config = File('$root/host/cfg/canoa.cfg')
      ..writeAsStringSync('''
[host.control]
listen = "127.0.0.1:${await freeLoopbackPort()}"
grants = { ${jsonEncode(browserId)} = ["services", "services.setup", "notify", "ledger.read"] }

[host.services.asks]
tick_ms = 50
together_seconds = 0

[host.agents.scripted]
program = ${jsonEncode(exampleBinary('stdio_agent'))}
args = ["--scripted", "--mcp-http", ${jsonEncode('--state=$root/host/agent.json')}]
shared = true
shared_idle_seconds = 1
listen = "127.0.0.1:${await freeLoopbackPort()}"
peers = [${jsonEncode(browserId)}]
''');
    final host = ServedProcess(
      binary: _hostBinary!,
      dir: Directory('$root/host'),
      config: config,
      method: method.id,
      environment: {
        'CANOA_CONFIG': config.path,
        'CLAUDE_CONFIG_DIR': '$root/host/claude',
        'CODEX_HOME': '$root/host/codex',
        'PI_CODING_AGENT_DIR': '$root/host/pi',
        'LOCALAPPDATA': '$root/host/data',
        'XDG_DATA_HOME': '$root/host/data',
        'PATH': '$root/host/bin${Platform.isWindows ? ';' : ':'}${Platform.environment['SystemRoot'] ?? '/usr/bin'}',
      },
    );
    await host.start();
    final controls = [for (var i = 0; i < 2; i++) servedControl(ServedHost.parse(host.listing(method))!, verify: prove)];
    // Two windows of the person's, each with its own link to the host.
    final windows = [for (final control in controls) AsksModel(ControlAsksHost(control))];
    final store = SessionStore(ledger: SessionLedger(MemoryLedgerBackend()));
    VerifiedAgent? client;
    addTearDown(() async {
      for (final window in windows) {
        window.dispose();
      }
      for (final control in controls) {
        await control.close();
      }
      await client?.close();
      store.dispose();
      browser.kill();
      await host.stop();
      for (var tries = 0; tries < 10; tries++) {
        try {
          dir.deleteSync(recursive: true);
          break;
        } on FileSystemException {
          await Future<void>.delayed(const Duration(milliseconds: 200));
        }
      }
    });

    // The key is turned away until the person accepts it on the host.
    await expectLater(controls.first.ready(wait: false).then((each) => each.call('asks/list', const {})), throwsA(anything));
    final accepted = await host.command(['accept', browserId]);
    expect(accepted.exitCode, 0, reason: '${accepted.stderr}');

    final connected = client = await connectVerifiedAcp(
      chatEndpoints(webSocket: host.urls['scripted']!),
      expectedPeerId: host.peer,
      verifyPeer: prove,
      decider: store.askPermission,
    );
    final opened = await connected.openSession(cwd: '$root/work');
    final session = store.addProviderSession(
      title: 'Portal', agent: 'scripted', peerId: connected.peerId, remoteSessionId: opened.id, cwd: '$root/work',
    );
    store.attachVerifiedClient(session.id, connected);

    for (final window in windows) {
      await window.start();
      expect(window.error, isNull);
      expect(window.asks, isEmpty);
    }

    // The agent leaves the ask and its turn ends; nobody is asked to do anything first.
    final left = jsonEncode({
      'title': 'Which database should the portal use?',
      'details': 'It keeps **accounts** and sessions.',
      'choices': [
        {'label': 'SQLite'},
        {'label': 'PostgreSQL', 'recommended': true},
      ],
      'meanwhile': 'I use SQLite for now.',
    });
    await store.sendTextTo(session, 'CallOn canoa-asks ask_add $left');
    expect(session.pendingPermissions, isEmpty);
    await _until(() => windows.every((window) => window.asks.length == 1), 'the push to reach both windows');
    final ask = windows.first.asks.single;
    expect(ask.session, opened.id);
    expect(ask.workspace, isNotEmpty);
    expect(ask.meanwhile, 'I use SQLite for now.');
    expect(ask.choices.map((each) => (each.label, each.recommended)), [('SQLite', false), ('PostgreSQL', true)]);

    // The agent goes on working while the ask stays open.
    await store.sendTextTo(session, 'Say going on');
    await _until(() => session.messages.any((message) => message.text == 'going on'), 'the next turn');
    expect(windows.first[ask.id]!.state, AskState.open);

    windows.first
      ..pick(ask.id, '2')
      ..write(ask.id, 'for the portal');
    windows.last.pick(ask.id, '1');
    final answered = await Future.wait([for (final window in windows) window.answer(ask.id)]);
    expect(answered.where((each) => each), hasLength(1), reason: 'two windows answering at once give one answer');
    final winner = windows[answered.indexOf(true)], other = windows[answered.indexOf(false)];
    expect(other.problem(ask.id)!.moved, isTrue);

    // The idle agent is handed the turn, which the app knows by what the host marked it with.
    await _until(() => session.messages.any((message) => store.askTurns.refsOf(message.text)?.contains(ask.id) ?? false), 'the turn with the answer');
    final turn = session.messages.firstWhere((message) => store.askTurns.refsOf(message.text) != null);
    expect(turn.text, contains(winner == windows.first ? 'PostgreSQL' : 'SQLite'));
    expect(askTurnBlocks(turn.text, [ask.id])[ask.id], isNotNull, reason: turn.text);

    // Both windows follow to "given" by the host's pushes alone.
    await _until(() => windows.every((window) => window[ask.id]!.delivery == AskDelivery.given), 'the delivery to be told');
    expect(windows.map((window) => window[ask.id]!.state), everyElement(AskState.delivered));
    expect(other[ask.id]!.answer!.choices, winner[ask.id]!.answer!.choices);

    // The conversation is closed and, once the host has let it go, opened again: the history is the agent's to replay, and
    // the words that were the answer are still an answer.
    await connected.close();
    client = null;
    final running = await controls.first.ready();
    for (var tries = 0; jsonEncode(await running.call('sessions/running', const {})).contains(opened.id); tries++) {
      expect(tries, lessThan(150), reason: 'the host kept the session running');
      await Future<void>.delayed(const Duration(milliseconds: 200));
    }
    final again = client = await connectVerifiedAcp(
      chatEndpoints(webSocket: host.urls['scripted']!),
      expectedPeerId: host.peer,
      verifyPeer: prove,
      decider: store.askPermission,
    );
    final ledger = SessionLedger(MemoryLedgerBackend());
    final entry = ledger.record(
      peerId: again.peerId, sessionId: opened.id, entry: 'scripted', place: SessionPlace.local,
      reopenBy: 'session/load', cwd: '$root/work',
    )!;
    final later = SessionStore(ledger: ledger);
    addTearDown(later.dispose);
    final reopened = await later.reopen(entry, again);
    await _until(() => reopened.messages.any((message) => message.text == turn.text), 'the history to be replayed');
    expect(later.askTurns.refsOf(turn.text), [ask.id]);

    // A CLI process sharing the home writes directly to the store. Both lists are already open.
    final added = await host.command([
      'asks', 'add', 'Keep the old index?', '--cwd', '$root/work', '--session', 'external', '--json',
    ]);
    expect(added.exitCode, 0, reason: '${added.stderr}');
    final external = jsonDecode(added.stdout as String)['ask']['id'] as String;
    await _until(() => windows.every((window) => window[external]?.title == 'Keep the old index?'), 'the external ask in both lists');
    windows.first.write(external, 'Keep it until Friday');
    expect(await windows.first.answer(external), isTrue);
    final waited = await host.command([
      'asks', 'waiting', '--cwd', '$root/work', '--session', 'external', '--json',
    ]);
    expect(waited.exitCode, 0, reason: '${waited.stderr}');
    final response = (jsonDecode(waited.stdout as String)['from_the_person'] as List).single;
    expect((response['id'], response['text']), (external, 'Keep it until Friday'));

    // A real stdio MCP client (`canoa mcp-asks`) sharing the home leaves an ask while both lists are open,
    // and receives the person's answer once on its next tool call.
    final mcp = await Process.start(
      _hostBinary!,
      ['mcp-asks', '--cwd', '$root/work', '--session', 'external-mcp'],
      environment: {
        'HOME': host.home,
        'USERPROFILE': host.home,
        'AGENTIC_PEER_HOME': host.state,
        'CANOA_CONFIG': config.path,
      },
    );
    final replies = StreamIterator(mcp.stdout.transform(utf8.decoder).transform(const LineSplitter()));
    var nextId = 0;
    Future<Map<String, dynamic>> mcpCall(String method, Map<String, Object?> params) async {
      final id = ++nextId;
      mcp.stdin.writeln(jsonEncode({'jsonrpc': '2.0', 'id': id, 'method': method, 'params': params}));
      await mcp.stdin.flush();
      expect(await replies.moveNext(), isTrue);
      final reply = jsonDecode(replies.current) as Map<String, dynamic>;
      expect(reply['id'], id);
      expect(reply['error'], isNull, reason: '$reply');
      return reply['result'] as Map<String, dynamic>;
    }
    Future<Map<String, dynamic>> mcpTool(String name, Map<String, Object?> args) async {
      final result = await mcpCall('tools/call', {'name': name, 'arguments': args});
      final content = (result['content'] as List).first as Map<String, dynamic>;
      return jsonDecode(content['text'] as String) as Map<String, dynamic>;
    }
    try {
      final init = await mcpCall('initialize', {'protocolVersion': '2025-03-26', 'capabilities': <String, Object?>{}});
      expect((init['serverInfo'] as Map)['name'], 'canoa-asks');
      mcp.stdin.writeln(jsonEncode({'jsonrpc': '2.0', 'method': 'notifications/initialized'}));
      await mcp.stdin.flush();
      final mcpAdded = await mcpTool('ask_add', {'title': 'Keep the audit log?'});
      final mcpAskId = (mcpAdded['ask'] as Map)['id'] as String;
      await _until(() => windows.every((window) => window[mcpAskId]?.title == 'Keep the audit log?'), 'the MCP ask in both lists');
      windows.last.write(mcpAskId, 'Keep it for 90 days');
      expect(await windows.last.answer(mcpAskId), isTrue);
      final delivered = await mcpTool('ask_list', {'state': 'all'});
      final fromPerson = (delivered['from_the_person'] as List).single as Map<String, dynamic>;
      expect((fromPerson['id'], fromPerson['text']), (mcpAskId, 'Keep it for 90 days'));
      final second = await mcpTool('ask_list', {'state': 'all'});
      expect((second['from_the_person'] as List?) ?? const [], isEmpty);
    } finally {
      await mcp.stdin.close();
      await replies.cancel();
      expect(await mcp.exitCode.timeout(const Duration(seconds: 15)), 0);
    }
  });
}
