// The built desktop app reaching an agent on another computer: its own key (from the library it carries) pairs by PIN with
// `canoa pair`, the person adds the connection in Hosts, starts a session there, and a prompt gets the scripted agent's answer,
// over loopback to a real `canoa serve`.
//
//   flutter test integration_test/remote_host_test.dart -d windows   (or -d linux)
//
// CANOA_TEST_HOST names a built canoa, with its examples (`stdio_agent`) beside it as `cargo build -p canoa-host --bin canoa
// --examples` leaves them; without it the test is skipped. The remote host and the app's key each have a folder of their own
// under a new temporary directory, and canoa.cfg is never read or written.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:canoa/auth/browser_peer_io.dart' show browserPeerBridge;
import 'package:canoa/auth/native_peer_bridge.dart';
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/main.dart';
import 'package:canoa/session_store.dart';
import 'package:canoa_native/canoa_native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:material_ui/material_ui.dart';

import '../test/fixtures/examples.dart';
import '../test/fixtures/permission_answers.dart';
import '../test/fixtures/serve_lines.dart';

final String? _hostBinary = switch (Platform.environment['CANOA_TEST_HOST']) {
  final String path when path.isNotEmpty => File(path).absolute.path,
  _ => null,
};

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  testWidgets(
    'the app pairs by PIN with a remote host, opens a session on it and gets the agent\'s answer',
    (tester) async {
      final agent = exampleBinary('stdio_agent') ?? fail(exampleMissing('stdio_agent')!);
      final dir = await Directory.systemTemp.createTemp('canoa-remote');
      final started = <Process>[];
      addTearDown(() async {
        for (final process in started) {
          process.kill();
          await process.exitCode;
        }
        try {
          await dir.delete(recursive: true);
        } on FileSystemException {
          // Windows may hold a file a moment longer.
        }
      });

      // The host reads no canoa.cfg of the person's: each command is given an empty one of its own.
      await File('${dir.path}/empty.cfg').writeAsString('');
      final remote = {
        'AGENTIC_PEER_HOME': '${dir.path}/remote',
        'CANOA_CONFIG': '${dir.path}/empty.cfg',
        'XDG_DOCUMENTS_DIR': '${dir.path}/documents',
      };
      final workspace = Directory('${dir.path}/work')..createSync();
      final serveConfig = File('${dir.path}/serve.cfg')
        ..writeAsStringSync(
          '[host.agents.Scripted]\nprogram = ${jsonEncode(agent)}\nargs = ["--scripted"]\nlisten = "127.0.0.1:0"\n',
        );

      // The machine that waits to pair, which is the remote host's own home: the key it pairs is then one it serves.
      final pairing = await Process.start(
        _hostBinary!,
        ['pair', '--listen', '127.0.0.1:0', '--method', 'noise', '--timeout-seconds', '120'],
        environment: remote,
      );
      started.add(pairing);
      pairing.stderr.transform(utf8.decoder).listen(stderr.write);
      final shown = Completer<Map<String, dynamic>>();
      pairing.stdout.transform(utf8.decoder).transform(const LineSplitter()).listen((line) {
        if (!shown.isCompleted) shown.complete(jsonDecode(line) as Map<String, dynamic>);
      });
      final waiting = await shown.future.timeout(const Duration(seconds: 30));

      // This app's key: the home it names, not the person's.
      browserPeerBridge = NativePeerBridge(CanoaNative.open, home: '${dir.path}/app');

      var saved = const CanoaConfig();
      final store = SessionStore();
      await tester.pumpWidget(CanoaApp(
        store: store,
        config: saved,
        writeConfig: (changed) async => saved = changed,
        pickFolder: () async => workspace.path,
      ));
      await tester.pumpAndSettle();

      Future<void> until(bool Function() done, String what, {Duration within = const Duration(seconds: 30)}) async {
        final deadline = DateTime.now().add(within);
        while (!done()) {
          if (DateTime.now().isAfter(deadline)) {
            final said = [
              for (final session in store.sessions) '${session.title}: ${[for (final message in session.messages) message.text]}',
            ];
            fail('timed out waiting for $what; the sessions are: ${said.join(' | ')}');
          }
          await tester.pump(const Duration(milliseconds: 100));
        }
      }

      bool showing(Finder finder) => finder.evaluate().isNotEmpty;

      await tester.tap(find.byKey(const ValueKey('section hosts')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('hosts-add')));
      await tester.pumpAndSettle();

      // Pairing by PIN, with this app's own key.
      expect(find.text('There, run: canoa pair --method noise'), findsOneWidget);
      await tester.enterText(find.widgetWithText(TextField, 'Where it waits to pair'), waiting['url'] as String);
      await tester.enterText(find.widgetWithText(TextField, 'PIN'), waiting['pin'] as String);
      final pair = find.widgetWithText(TextButton, 'Pair');
      await tester.ensureVisible(pair);
      await tester.tap(pair);
      await until(() => showing(find.textContaining('Paired under Noise')), 'the pairing to finish');
      expect(await pairing.exitCode.timeout(const Duration(seconds: 15)), 0);
      expect(find.widgetWithText(TextField, waiting['peer'] as String), findsOneWidget, reason: 'the id that machine proved is pinned');

      // The remote host serves the scripted agent, under the home that now trusts this key.
      final host = await Process.start(_hostBinary!, ['serve', '--config', serveConfig.path], environment: remote);
      started.add(host);
      host.stderr.transform(utf8.decoder).listen(stderr.write);
      final entry = (await readServeLines(host)).first;
      expect(entry['peer'], waiting['peer'], reason: 'one home, one id');

      // Add it as a direct endpoint.
      await tester.enterText(find.byKey(const ValueKey('connection-name')), 'Remote');
      await tester.ensureVisible(find.text('Direct ACP endpoint'));
      await tester.tap(find.text('Direct ACP endpoint'));
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.byKey(const ValueKey('connection-address')));
      await tester.enterText(find.byKey(const ValueKey('connection-address')), entry['url'] as String);
      final add = find.byKey(const ValueKey('connection-add'));
      await tester.ensureVisible(add);
      await tester.tap(add);
      await tester.pumpAndSettle();
      expect(saved.connections.single.name, 'Remote');
      expect(saved.connections.single.peer, waiting['peer']);
      expect(saved.connections.single.method, 'noise');

      // A session from Hosts, and a prompt.
      await tester.tap(find.byKey(const ValueKey('host-row connection:Remote')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('host-new-session')));
      await tester.pumpAndSettle();
      await tester.enterText(find.byKey(const ValueKey('start-workspace')), workspace.path);
      await tester.enterText(find.byKey(const ValueKey('start-title')), 'Remote work');
      expect(find.byKey(const ValueKey('start-session')), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('start-session')));
      await tester.pumpAndSettle();

      // The session is in Conversations, which the selector goes back to.
      await until(() => showing(find.byKey(const ValueKey('section conversations'))), 'the selector');
      await tester.tap(find.byKey(const ValueKey('section conversations')));
      await tester.pumpAndSettle();
      await until(() => showing(find.text('Remote work')), 'the session to be listed');
      await tester.tap(find.text('Remote work').first);
      await tester.pumpAndSettle();
      final composer = find.descendant(of: find.byKey(const Key('composer')), matching: find.byType(TextField));
      await until(() => showing(composer), 'the session to open');
      await tester.tap(composer);
      await tester.enterText(composer, 'hello');
      await tester.pump();
      await tester.tap(find.byTooltip('Send'));
      // The scripted agent asks before it edits: the person allows it once.
      final answer = find.textContaining('Renamed everywhere.', findRichText: true);
      final deadline = DateTime.now().add(const Duration(seconds: 60));
      while (!showing(answer)) {
        if (DateTime.now().isAfter(deadline)) fail('timed out waiting for the scripted answer');
        if (showing(find.byKey(const Key('permission-card')))) {
          await answerKind(tester, 'allow_once');
        }
        await tester.pump(const Duration(milliseconds: 200));
      }
    },
    skip: _hostBinary == null,
  );
}
