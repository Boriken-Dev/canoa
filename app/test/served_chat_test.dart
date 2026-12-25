// A page the host served has no file system, so its chat has no scratch folder of its own to name: it starts as a Chat unless
// a workspace is chosen, and the host makes the chat's folder when the session opens (the same request the extension's own
// chat makes, marked as the person's own).
@TestOn('vm')
library;

import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:caney/window_files.dart' show PickedFiles;
import 'package:canoa/acp/client.dart';
import 'package:canoa/acp/served_host.dart';
import 'package:canoa/auth/peer_proof.dart';
import 'package:canoa/desktop/host_control.dart';
import 'package:canoa/desktop/host_tool.dart';
import 'package:canoa/ledger/session_ledger.dart';
import 'package:canoa/served/served_app.dart';
import 'package:canoa/session_store.dart';
import 'package:canoa/workspace/site.dart';
import 'package:canoa/workspace/site_meta.dart';
import 'package:coqui_transport_web/coqui_transport_web.dart' show WebEndpoints;
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';

import 'fixtures/app_fixture.dart';
import 'fixtures/host_list.dart';
import 'fixtures/options_agent.dart';
import 'fixtures/window_file.dart';

/// A control channel that grants the ledger and optionally answers upload/read/scratch calls.
final class _Control implements HostLink {
  _Control({this.onRequest});

  final FutureOr<Object?> Function(String method, Map<String, Object?> params)? onRequest;
  final _out = StreamController<String>();
  final asked = <(String, Map<String, Object?>)>[];

  @override
  Stream<String> get messages => _out.stream;

  @override
  Future<void> send(String message) async {
    final request = jsonDecode(message) as Map<String, Object?>;
    final method = request['method']! as String;
    final params = (request['params'] as Map<Object?, Object?>?)?.cast<String, Object?>() ?? const <String, Object?>{};
    asked.add((method, params));
    final custom = await onRequest?.call(method, params);
    final result = custom ?? switch (method) {
      'host/grants' => {'grants': ['ledger.read', 'ledger.write']},
      'ledger/list' => {'records': <Object?>[]},
      _ => null,
    };
    _out.add(jsonEncode(result == null
        ? {'jsonrpc': '2.0', 'id': request['id'], 'error': {'code': -32001, 'message': 'no grant'}}
        : {'jsonrpc': '2.0', 'id': request['id'], 'result': result}));
  }

  @override
  Future<void> close() => _out.close();
}

void main() {
  testWidgets('the served host index keeps missing agents out of session choices', (tester) async {
    var missing = 'Codex';
    final client = MockClient((_) async => http.Response(hostList({
      'peer': 'sha256:${'a' * 64}',
      'method': 'noise',
      'entries': [
        for (final agent in ['Claude', 'Codex']) {
          'name': agent, 'kind': 'agent', 'url': 'ws://127.0.0.1:1/${agent.toLowerCase()}',
          if (agent == missing) 'missing': [agent.toLowerCase()],
        },
      ],
    }), 200));
    addTearDown(client.close);
    final served = (await tester.runAsync(() => ServedApp.discover(
      base: Uri.parse('http://127.0.0.1:1/'), client: client,
      control: (_) => HostControl.dialing(() async => _Control()),
    )))!;
    final store = SessionStore(ledger: SessionLedger(MemoryLedgerBackend()));
    await pumpApp(tester, store, host: served.supervisor, served: served);
    await newSession(tester);
    await tester.tap(find.byKey(const Key('new-session-source')));
    await frames(tester);
    expect(find.byKey(const Key('source Claude')), findsOneWidget);
    expect(find.byKey(const Key('source Codex')), findsNothing);
    await closePicker(tester);
    missing = 'Claude';
    await tester.runAsync(served.refreshEntries);
    await frames(tester);
    await tester.tap(find.byKey(const Key('new-session-source')));
    await frames(tester);
    expect(find.byKey(const Key('source Claude')), findsNothing);
    expect(find.byKey(const Key('source Codex')), findsOneWidget);
    await finish(tester);
  });

  testWidgets('a served page starts as a Chat with no workspace chosen, and Workspace is still offered', (tester) async {
    final host = ServedHost(
      peer: 'sha256:${'a' * 64}',
      method: PeerMethod.noise,
      entries: const [ServedEntry(name: 'Agent', kind: 'agent', url: 'ws://127.0.0.1:1/agent')],
      control: const ServedEntry(name: '@control', kind: 'control', url: 'ws://127.0.0.1:1/control'),
    );
    final store = SessionStore(ledger: SessionLedger(MemoryLedgerBackend()));
    await pumpApp(tester, store, host: ServedSupervisor(host), served: ServedApp.over(host, HostControl.dialing(() async => _Control())));
    await newSession(tester);
    final draft = store.selected!;
    expect(draft.kind, SessionKind.chat);
    expect(draft.cwd, isNull);
    expect(find.byKey(const Key('new-session-kind')), findsOneWidget);
    expect(find.byKey(const Key('new-session-folder')), findsNothing, reason: 'a chat names no workspace');
    await chooseWorkspace(tester);
    expect(draft.kind, SessionKind.workspace);
    expect(find.byKey(const Key('new-session-folder')), findsOneWidget);
    await finish(tester);
  });

  test('the page asks the host for the chat folder as its own session of a site name the host accepts', () {
    expect(siteFqdn('https://$servedSite/'), servedSite, reason: 'a name the host takes as one safe folder name');
    final meta = siteSetup(servedSite).meta![siteMeta]! as Map;
    expect(meta, {'site': servedSite, 'own': true});
    expect(madeFolder({'_meta': {siteMeta: {'site': servedSite, 'id': 'abc', 'folder': '/docs/Canoa/scratch/app/abc'}}}),
        (id: 'abc', folder: '/docs/Canoa/scratch/app/abc'));
    expect(madeFolder({'_meta': {siteMeta: {'site': servedSite}}}), isNull, reason: 'a host that made none is an error, not a guess');
  });

  testWidgets('a served page reads an uploaded text attachment from the host when sending a prompt', (tester) async {
    final uploaded = <int>[];
    final control = _Control(onRequest: (method, params) {
      return switch (method) {
        'host/grants' => {'grants': ['ledger.read', 'ledger.write', 'files']},
        'fs/scratch' => {'path': '/host/scratch/o1', 'made': true},
        'upload/put' => () {
          uploaded.addAll(base64Decode(params['data']! as String));
          return {'id': 'u1', 'path': '/host/uploads/u1-notes.txt', 'name': 'notes.txt', 'size': uploaded.length};
        }(),
        'fs/read' when params['path'] == '/host/uploads/u1-notes.txt' => {
          'path': '/host/uploads/u1-notes.txt',
          'name': 'notes.txt',
          'size': uploaded.length,
          'kind': 'text',
          'mime': 'text/plain',
          'truncated': false,
          'offset': 0,
          'data': base64Encode(uploaded),
        },
        _ => null,
      };
    });
    final host = ServedHost(
      peer: 'sha256:${'a' * 64}',
      method: PeerMethod.noise,
      entries: const [ServedEntry(name: 'Agent', kind: 'agent', url: 'ws://127.0.0.1:1/agent')],
      control: const ServedEntry(name: '@control', kind: 'control', url: 'ws://127.0.0.1:1/control'),
    );
    final agent = OptionsAgent();
    const noteText = 'hello from uploaded host file\nline 2';
    await pumpApp(
      tester,
      null,
      host: ServedSupervisor(host),
      served: ServedApp.over(host, HostControl.dialing(() async => control)),
      pickFiles: (_) async => PickedFiles([TextWindowFile('notes.txt', noteText)]),
      connectEndpoint: (WebEndpoints endpoints, {required String pinnedPeerId, required PeerMethod method,
          Duration timeout = const Duration(seconds: 10), AgentDecider? decider, AgentElicitor? elicitor,
          AgentSecrets? secrets, Map<String, Object?> initializeMeta = const {}}) async {
        final link = agent.openLink('over the endpoint');
        final client = VerifiedAgent.fromChild(
          label: 'Agent', messages: link.messages, send: link.send, close: link.close,
          decider: decider, elicitor: elicitor, initializeMeta: initializeMeta,
        );
        await client.initialize();
        return client;
      },
    );
    await newSession(tester);
    await chooseWorkspace(tester);
    await openFolder(tester);
    await settle(tester);
    await tester.tap(find.byKey(const Key('composer-plus')));
    await frames(tester);
    await tester.tap(find.text('Add files or images…'));
    await settle(tester, 150);
    expect(find.text('notes.txt'), findsOneWidget);

    await send(tester, 'Look at notes');
    await settle(tester, 200);

    expect(control.asked.map((call) => call.$1), containsAll(['upload/put', 'fs/read']));
    final readCall = control.asked.firstWhere((call) => call.$1 == 'fs/read');
    expect(readCall.$2['path'], '/host/uploads/u1-notes.txt');
    expect(readCall.$2['raw'], isTrue);
    final prompt = agent.requests.where((req) => req['method'] == 'session/prompt').single;
    final blocks = (prompt['params'] as Map)['prompt'] as List;
    expect(blocks.any((block) => block is Map && block['type'] == 'resource' && (block['resource'] as Map?)?['text'] == noteText), isTrue);
    await finish(tester);
  });
}
