// The desktop app signs in to a server's portal from the Add connection dialog, in the built app, over a real portal on loopback.
//
// The portal is Unix-only, so it runs elsewhere (WSL) with stand-in accounts and stand-in hosts, and the test is pointed at it:
//
//   CANOA_TEST_PORTAL=http://localhost:PORT CANOA_TEST_PORTAL_USER=<account> CANOA_TEST_PORTAL_PASSWORD=<its password> \
//     CANOA_TEST_HOST=<a built canoa, which prints the app's id for the comparison> flutter test integration_test/portal_sign_in_test.dart -d windows
//
// Without CANOA_TEST_PORTAL the test is skipped, and says so. The portal is the lib test `serve_for_a_browser` of canoa-host
// (`--features portal`, see the portal's AGENTS.md); its stand-in hosts answer each channel message with the account's name, the
// channel and the message, and accept any key a client asks it to pair.
//
// What it shows: caney's screen over the app's HTTP client with a cookie jar signs in; the person's host is read from the portal's
// list; the app's own key (the Noise key of its home, as `canoa id` prints it) is introduced (`POST /portal/pair`); and the control
// channel opens through the portal's WebSocket with the session. The stand-in hosts accept any key, so it cannot show the key
// proof or a session on a real host.
import 'dart:io';

import 'package:canoa/auth/browser_peer_io.dart' show browserPeerBridge, localBrowserPeerId;
import 'package:canoa/auth/native_peer_bridge.dart';
import 'package:canoa/auth/peer_proof.dart' show PeerMethod;
import 'package:canoa/connect_dialog.dart';
import 'package:canoa/config/connection.dart';
import 'package:canoa_native/canoa_native.dart';
import 'package:canoa/served/portal_link.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:material_ui/material_ui.dart';

Future<void> _until(WidgetTester tester, Finder finder, {Duration within = const Duration(seconds: 30)}) async {
  final end = DateTime.now().add(within);
  while (finder.evaluate().isEmpty) {
    if (DateTime.now().isAfter(end)) {
      final shown = [for (final text in find.byType(Text).evaluate()) (text.widget as Text).data ?? (text.widget as Text).textSpan?.toPlainText()];
      fail('never saw $finder; the screen shows $shown');
    }
    await tester.pump(const Duration(milliseconds: 100));
    // The sockets of the test answer in real time.
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 50)));
  }
}

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  final portal = Platform.environment['CANOA_TEST_PORTAL'];
  final user = Platform.environment['CANOA_TEST_PORTAL_USER'];
  final password = Platform.environment['CANOA_TEST_PORTAL_PASSWORD'];
  final canoa = switch (Platform.environment['CANOA_TEST_HOST']) {
    final String path when path.isNotEmpty => File(path).absolute.path,
    _ => null,
  };

  testWidgets('signing in to a portal from the connect dialog, then its host and its channel', (tester) async {
    // The app's key lives in a home of the test's own, never the person's.
    final appHome = await Directory.systemTemp.createTemp('canoa-portal-app');
    addTearDown(() async {
      try {
        await appHome.delete(recursive: true);
      } on FileSystemException {
        // Windows may hold a file a moment longer.
      }
    });
    browserPeerBridge = NativePeerBridge(CanoaNative.open, home: appHome.path);
    final added = <Connection>[];
    await tester.pumpWidget(MaterialApp(
      home: Builder(builder: (context) => TextButton(
        onPressed: () => showAddConnectionDialog(context, onAdd: (connection) async => added.add(connection), inBrowser: false),
        child: const Text('open'),
      )),
    ));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();

    await tester.enterText(find.byKey(const ValueKey('portal-address')), portal!);
    await tester.tap(find.byKey(const ValueKey('portal-sign-in')));
    await _until(tester, find.byKey(const ValueKey('sign-in-account')));

    await tester.enterText(find.byKey(const ValueKey('sign-in-account')), user!);
    await tester.enterText(find.byKey(const ValueKey('sign-in-secret-password')), password!);
    await tester.pump();
    await tester.tap(find.byKey(const ValueKey('sign-in-submit')));
    await _until(tester, find.byKey(const ValueKey('portal-note')));

    final note = tester.widget<Text>(find.byKey(const ValueKey('portal-note'))).data!;
    expect(note, startsWith('Signed in as $user.'));
    expect(note, isNot(contains('has no key of its own')));
    expect(note, contains('own key was introduced to that host'), reason: 'the dialog has the portal introduce the app\'s key: $note');
    final own = await tester.runAsync(() => localBrowserPeerId(PeerMethod.noise));
    final printed = await tester.runAsync(() => Process.run(canoa!, ['id', '--identity', '${appHome.path}/identity-noise']));
    expect(printed!.exitCode, 0, reason: printed.stderr as String);
    expect(own, (printed.stdout as String).trim(), reason: 'the id introduced is the home\'s Noise key, as canoa prints it');
    final peer = tester.widget<TextField>(find.byKey(const ValueKey('connection-peer'))).controller!.text;
    expect(peer, matches(RegExp(r'^sha256:[0-9a-f]{64}$')), reason: 'the host the portal started lists its id');

    // What the saved connection then finds: the link that signed in, with its cookie.
    final link = PortalLinks.of('$portal/');
    expect(link, isNotNull);
    final host = (await tester.runAsync(link!.host))!;
    expect(host.user, user);
    expect(host.peer, peer);
    expect(host.control, isNotNull);

    final session = link.session(host, localPeer: localBrowserPeerId);
    await tester.runAsync(() async {
      expect(await session.active(), isTrue);
      await session.pair(host.method);
      final channel = await link.dialer!(Uri.parse(host.control!.url), const Duration(seconds: 10), const []);
      final reply = channel.messages.first.timeout(const Duration(seconds: 10));
      await channel.send('hello');
      expect(await reply, '$user/control:hello');
      await channel.close();
    });

    await tester.tap(find.byKey(const ValueKey('connection-add')));
    await tester.pumpAndSettle();
    expect(added.single.peer, peer, reason: 'the app can prove by the host\'s method now, so the person can add it');
    expect(added.single.method, host.method.id);
    PortalLinks.reset();
  }, skip: portal == null || user == null || password == null || canoa == null);
}
