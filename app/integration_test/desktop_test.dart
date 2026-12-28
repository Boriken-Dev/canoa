// The desktop app on a real desktop: its tray icon through caney, canoa running as its child, a browser's key reaching a hosted
// agent, and what the app shows of what it hosts. Closing and reopening the main window is in popout_test.dart, whose app makes
// the window as a person's start does.
//
//   flutter test integration_test/desktop_test.dart -d windows   (or -d linux)
//
// CANOA_TEST_HOST names a built canoa, with its examples beside it as `cargo build -p canoa-host --bin canoa
// --examples` leaves them, web_peer among them for the browser's proof. Without CANOA_TEST_HOST the test is skipped.
import 'dart:io';

import 'package:canoa/acp/connect.dart';
import 'package:canoa/auth/peer_proof.dart';
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/desktop/desktop_shell_io.dart';
import 'package:canoa/desktop/host_supervisor.dart';
import 'package:canoa/desktop/host_tool_io.dart';
import 'package:canoa/desktop/hosting_panel.dart' show HostingPanel;
import 'package:canoa/main.dart';
import 'package:canoa/session_store.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';

import '../test/fixtures/web_peer_bridge.dart';

final String? _hostBinary = Platform.environment['CANOA_TEST_HOST'];

String _example(String name) {
  final examples = File(_hostBinary!).absolute.parent.uri.resolve('examples/').toFilePath();
  return '$examples${Platform.isWindows ? '$name.exe' : name}';
}

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  testWidgets(
    'the host runs as a child and serves a paired browser, and the app shows what it hosts',
    (tester) async {
      final dir = await Directory.systemTemp.createTemp('canoa-desktop');
      final cfg = File('${dir.path}${Platform.pathSeparator}canoa.cfg');
      final config = const CanoaConfig().withHostAgent(
        name: 'fixture',
        program: _example('stdio_agent'),
        listen: '127.0.0.1:0',
      );
      await cfg.writeAsString(config.encode());
      final host = HostSupervisor(
        ProcessHostTool(_hostBinary!, environment: {'AGENTIC_PEER_HOME': '${dir.path}/home'}),
      );
      final hosting = ValueNotifier<int>(0);
      final shell = TrayShell();
      await shell.initialize(config, onSettings: () {}, onHosting: () => hosting.value++);
      final browser = await WebPeerBridge.start();
      addTearDown(() async {
        browser.kill();
        await host.stop();
        await shell.dispose();
        await dir.delete(recursive: true);
      });

      Future<void> until(Future<bool> Function() done, String what) async {
        final deadline = DateTime.now().add(const Duration(seconds: 30));
        while (!await done()) {
          if (DateTime.now().isAfter(deadline)) fail('timed out waiting for $what');
          await tester.pump(const Duration(milliseconds: 100));
        }
      }

      await tester.pumpWidget(
        CanoaApp(
          store: SessionStore(),
          config: config,
          shell: shell,
          host: host,
          hostingSignal: hosting,
        ),
      );
      await host.apply(configPath: cfg.path);
      await until(() async => host.phase == HostPhase.running, 'the host to run');
      final hostPid = host.pid;
      debugPrint('platform ${Platform.operatingSystem}: tray shown ${shell.hasTray}, host pid $hostPid');

      // A browser's key: turned away, paired by the person, then served.
      final url = host.served.single.url;
      final method = PeerMethod.parse(host.served.single.method!);
      Future<String> browserTurn() async {
        final client = await connectVerifiedAcp(
          chatEndpoints(webSocket: url),
          expectedPeerId: host.peerId!,
          verifyPeer: (channel, expected) => provePeer(browser, channel, expected, method: method),
        );
        try {
          final opened = await client.openSession(cwd: dir.path);
          final written = StringBuffer();
          final listening = client.updates.listen((update) => written.write(update.text ?? ''));
          await client.prompt(opened.id, 'hello');
          await Future<void>.delayed(const Duration(milliseconds: 100));
          await listening.cancel();
          return written.toString();
        } finally {
          await client.close();
        }
      }

      await expectLater(browserTurn(), throwsA(anything));
      final browserId = await browser.localId(method);
      await host.accept(browserId);
      expect(await browserTurn(), 'echo: hello');

      // Hosting is Local's overview in the Hosts section, which the tray's Hosting item opens (its callback is `hosting`).
      hosting.value++;
      await tester.pumpAndSettle();
      expect(find.text('Hosting, on this computer only.'), findsOneWidget);
      // The agent's name is also a choice elsewhere in the app, so it is looked for in the panel.
      expect(find.descendant(of: find.byType(HostingPanel), matching: find.text('fixture')), findsOneWidget);
      expect(find.textContaining(url), findsOneWidget);
      expect(find.text(browserId), findsOneWidget, reason: 'the paired key, listed');
      expect(find.text(host.peerId!), findsOneWidget, reason: 'the id a browser pins');
      await tester.tap(find.byKey(const ValueKey('section conversations')));
      await tester.pumpAndSettle();

      await host.stop();
      expect(Process.killPid(hostPid!), isFalse, reason: 'stopping ended the host');
      expect(host.served, isEmpty);
    },
    skip: _hostBinary == null,
  );
}
