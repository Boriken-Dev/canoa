// The app's own peer key, run by the host library, against real hosts: it is turned away until a host accepts it, pairs by PIN with
// `canoa pair`, proves a `canoa serve` and chats through the proof, binds the scripted secret flow by the Diffie-Hellman of the two
// static keys, and is the key of its home's `identity-noise` and nothing more.
//
//   cargo build -p canoa-host --bin canoa --examples -p canoa-ffi --lib
//   CANOA_TEST_LIBRARY=../target/debug/canoa_ffi.dll CANOA_TEST_HOST=../target/debug/canoa flutter test test/native_peer_host_test.dart
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:canoa/acp/browser_connect.dart';
import 'package:canoa/acp/client.dart';
import 'package:canoa/acp/connect.dart' show chatEndpoints;
import 'package:canoa/auth/browser_peer.dart';
import 'package:canoa/auth/browser_peer_io.dart' show browserPeerBridge;
import 'package:canoa/auth/native_peer_bridge.dart';
import 'package:canoa/session_store.dart';
import 'package:canoa_native/canoa_native.dart';
import 'package:coqui_acp/secret.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/examples.dart';
import 'fixtures/secret_host.dart' show schema;
import 'fixtures/serve_lines.dart';

String? _path(String name) => switch (Platform.environment[name]) {
  final String path when path.isNotEmpty => File(path).absolute.path,
  _ => null,
};

final String? _library = _path('CANOA_TEST_LIBRARY');
final String? _hostBinary = _path('CANOA_TEST_HOST');

const _password = 'Tr0ub4dor.3/x+y=?qZ_9';

Future<void> _until(bool Function() done, String what) async {
  final deadline = DateTime.now().add(const Duration(seconds: 30));
  while (!done()) {
    if (DateTime.now().isAfter(deadline)) fail('timed out waiting for $what');
    await Future<void>.delayed(const Duration(milliseconds: 20));
  }
}

void main() {
  final skip = _library == null || _hostBinary == null || exampleBinary('stdio_agent') == null
      ? 'CANOA_TEST_LIBRARY and CANOA_TEST_HOST name a built canoa_ffi and canoa, with the examples built'
      : null;
  late Directory dir;
  late Process host;
  late String url;
  late String hostId;
  late NativePeerBridge bridge;
  final started = <Process>[];

  // A host reads no canoa.cfg of the person's who runs the test: each command is given an empty one of its own.
  Map<String, String> environment(String home) => {
    'AGENTIC_PEER_HOME': '${dir.path}/$home',
    'CANOA_CONFIG': '${dir.path}/empty.cfg',
    'XDG_DOCUMENTS_DIR': '${dir.path}/documents',
  };

  Future<ProcessResult> command(String home, List<String> args) =>
      Process.run(_hostBinary!, args, environment: environment(home));

  setUpAll(() async {
    if (skip != null) return;
    dir = await Directory.systemTemp.createTemp('canoa-native-peer');
    await File('${dir.path}/empty.cfg').writeAsString('');
    final config = File('${dir.path}/canoa.cfg');
    await config.writeAsString(
      '[host.agents.Scripted]\nprogram = ${jsonEncode(exampleBinary('stdio_agent'))}\n'
      'args = ["--scripted", "--mcp-http", "--modes=default,bypassPermissions"]\nlisten = "127.0.0.1:0"\n',
    );
    // No --method: a fresh home makes the key a Noise host's own.
    host = await Process.start(
      _hostBinary!,
      ['serve', '--config', config.path],
      environment: environment('remote'),
    );
    host.stderr.transform(utf8.decoder).listen(stderr.write);
    final entry = (await readServeLines(host)).first;
    expect(entry['method'], 'noise');
    url = entry['url'] as String;
    hostId = entry['peer'] as String;
    bridge = NativePeerBridge(() => CanoaNative.open(path: _library), home: '${dir.path}/app');
    browserPeerBridge = bridge;
  });

  tearDownAll(() async {
    if (skip != null) return;
    for (final process in [host, ...started]) {
      process.kill();
      await process.exitCode;
    }
    await dir.delete(recursive: true);
  });

  Future<VerifiedAgent> connect(SessionStore store) => connectBrowserAcp(
    chatEndpoints(webSocket: url, preferWebTransport: false),
    pinnedPeerId: hostId,
    method: PeerMethod.noise,
    decider: store.askPermission,
    elicitor: store.askQuestion,
    secrets: store,
  );

  test('the key is turned away until the person accepts it on the host', () async {
    await expectLater(connect(SessionStore()), throwsA(anything));
    final accepted = await command('remote', ['accept', await localBrowserPeerId(PeerMethod.noise)]);
    expect(accepted.exitCode, 0, reason: accepted.stderr as String);
  }, skip: skip);

  test('it pairs by PIN with a machine running canoa pair, which then lists it accepted', () async {
    final process = await Process.start(
      _hostBinary!,
      ['pair', '--listen', '127.0.0.1:0', '--method', 'noise', '--timeout-seconds', '60'],
      environment: environment('paired'),
    );
    started.add(process);
    process.stderr.transform(utf8.decoder).listen(stderr.write);
    // The PIN is shown once the machine listens, as one line; a probe connection would count as a failed attempt.
    // Its output is read to the end: a host whose standard output closes ends when it next writes.
    final first = Completer<String>();
    process.stdout.transform(utf8.decoder).transform(const LineSplitter()).listen((line) {
      if (!first.isCompleted) first.complete(line);
    });
    final line = await first.future.timeout(const Duration(seconds: 30));
    final shown = jsonDecode(line) as Map<String, dynamic>;
    expect(await pairBrowserAcp(Uri.parse(shown['url'] as String), shown['pin'] as String), shown['peer']);
    expect(await process.exitCode.timeout(const Duration(seconds: 10)), 0);
    final peers = await command('paired', ['peers', '--format', 'json']);
    expect(peers.exitCode, 0, reason: peers.stderr as String);
    expect(peers.stdout as String, contains(await localBrowserPeerId(PeerMethod.noise)));
  }, skip: skip);

  test('a session opens through the proof and a prompt gets the scripted answer', () async {
    final client = await connect(SessionStore());
    try {
      final opened = await client.openSession(cwd: dir.path);
      final said = StringBuffer();
      final listening = client.updates.listen((update) {
        if (update.kind == 'agent_message_chunk') said.write(update.text ?? '');
      });
      await client.prompt(opened.id, 'hello');
      await Future<void>.delayed(const Duration(milliseconds: 50));
      await listening.cancel();
      expect(said.toString(), 'Renamed everywhere.', reason: 'the scripted agent\'s answer to its first prompt');
    } finally {
      await client.close();
    }
  }, skip: skip);

  test('the scripted secret flow is bound by x25519-hmac-sha256, and only the handle reaches the transcript', () async {
    final store = SessionStore();
    final client = await connect(store);
    expect(client.noiseSecrets, isNotNull, reason: 'the proof gave the host\'s static key, so the app binds by it');
    final opened = await client.openSession(cwd: dir.path);
    final session = store.addProviderSession(title: 'Deploy', agent: 'Scripted', peerId: client.peerId, remoteSessionId: opened.id);
    store.attachVerifiedClient(session.id, client, record: false);
    final said = StringBuffer();
    final listening = client.updates.listen((update) => said.write(update.text ?? ''));

    final asking = client.prompt(opened.id, 'Secret secret_request ${jsonEncode({'message': 'Registry login', 'schema': schema})}');
    await _until(() => session.pendingSecrets.isNotEmpty, 'the host to ask the app');
    final prompt = session.pendingSecrets.single as SecretRequestPrompt;
    final environment = store.secretEnvironment(prompt);
    final now = DateTime.now().millisecondsSinceEpoch ~/ 1000;
    final collector = await environment.verifier.collector(prompt.host, AcpSecretMethod.request, prompt.request.context, prompt.request.recipient, now);
    final sealed = {'password': await collector.seal('password', _password)};
    const plain = '{"user":"ana"}';
    final auth = await collector.authenticate(environment.prover, plain, sealed, now);
    expect(auth.method, acpBindingDh);
    store.answerSecret(session, prompt, AcpSecretAccepted(plain, sealed, auth));
    await asking;
    final answer = jsonDecode(said.toString()) as Map<String, Object?>;
    expect(answer['status'], 'accepted', reason: said.toString());
    final handle = (answer['handles']! as Map)['password']! as String;
    expect(handle, startsWith('secret_'));
    expect(said.toString(), isNot(contains(_password)));
    expect(session.messages.map((message) => message.text).join('\n'), isNot(contains(_password)));
    await listening.cancel();
    await client.close();
  }, skip: skip);

  test('its id is the one canoa prints for the home\'s identity-noise, and that is the only file the home holds', () async {
    final printed = await command('remote', ['id', '--identity', '${dir.path}/app/identity-noise']);
    expect(printed.exitCode, 0, reason: printed.stderr as String);
    expect((printed.stdout as String).trim(), await localBrowserPeerId(PeerMethod.noise));
    final held = [for (final entry in Directory('${dir.path}/app').listSync()) entry.uri.pathSegments.where((s) => s.isNotEmpty).last];
    expect(held, ['identity-noise']);
  }, skip: skip);
}
