// The desktop app signs in to a server's portal from the Add connection dialog, in the built app, over a real portal on loopback.
//
// The portal is Unix-only, so it runs elsewhere (WSL) with stand-in accounts and stand-in hosts, and the test is pointed at it:
//
//   CANOA_TEST_PORTAL=http://localhost:PORT CANOA_TEST_PORTAL_USER=<account> CANOA_TEST_PORTAL_PASSWORD=<its password> \
//     flutter test integration_test/portal_sign_in_test.dart -d windows
//
// Without CANOA_TEST_PORTAL the test is skipped, and says so. The portal is the lib test `serve_for_a_browser` of canoa-host
// (`--features portal`, see the portal's AGENTS.md); its stand-in hosts answer each channel message with the account's name, the
// channel and the message, and accept any key a client asks it to pair.
//
// What it shows: caney's screen over the app's HTTP client with a cookie jar signs in; the person's host is read from the portal's
// list; the app's key is introduced (`POST /portal/pair`, here under an id the test makes up, since this build has no peer key); and
// the control channel opens through the portal's WebSocket with the session. What it cannot show is the key proof and a session on
// the host: see the report of the run that wrote it.
import 'dart:io';

import 'package:canoa/connect_dialog.dart';
import 'package:canoa/config/connection.dart';
import 'package:canoa/served/portal_link.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:material_ui/material_ui.dart';

Future<void> _until(WidgetTester tester, Finder finder, {Duration within = const Duration(seconds: 30)}) async {
  final end = DateTime.now().add(within);
  while (finder.evaluate().isEmpty) {
    if (DateTime.now().isAfter(end)) {
      final shown = [for (final text in find.byType(Text).evaluate()) (text.widget as Text).data ?? (text.widget as Text).textSpan?.toPlainText()];
      fail('never saw ${finder.description}; the screen shows $shown');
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

  testWidgets('signing in to a portal from the connect dialog, then its host and its channel', (tester) async {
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
    expect(note, contains('has no key of its own'), reason: 'this build has no peer key, and the dialog says so');
    final peer = tester.widget<TextField>(find.byKey(const ValueKey('connection-peer'))).controller!.text;
    expect(peer, matches(RegExp(r'^sha256:[0-9a-f]{64}$')), reason: 'the host the portal started lists its id');

    // What the saved connection then finds: the link that signed in, with its cookie.
    final link = PortalLinks.of('$portal/');
    expect(link, isNotNull);
    final host = (await tester.runAsync(link!.host))!;
    expect(host.user, user);
    expect(host.peer, peer);
    expect(host.control, isNotNull);

    final session = link.session(host, localPeer: (method) async => 'sha256:${'c' * 64}');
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
    expect(added, isEmpty, reason: 'no proof method is chosen that this build can run, so nothing is saved without one');
    PortalLinks.reset();
  }, skip: portal == null || user == null || password == null);
}
