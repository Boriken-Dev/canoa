// The desktop app signs in to a server's portal from the Add connection dialog, in the built app, over a real portal on loopback,
// and opens a session on the person's host through it.
//
// The portal is Unix-only, so it runs elsewhere (WSL): the lib test `serve_for_a_desktop` of canoa-host (`--features portal`, see the
// portal's AGENTS.md) serves two. The first has stand-in accounts and, for each, a real `canoa serve --portal` host with a scripted
// agent, which checks the key of every connection, so only a key it accepted gets in. The second has stand-in hosts and a rule that
// lets a first sign-in set a code up. The test is pointed at them:
//
//   CANOA_TEST_PORTAL=http://localhost:PORT CANOA_TEST_PORTAL_USER=<account> CANOA_TEST_PORTAL_PASSWORD=<its password> \
//     CANOA_TEST_PORTAL_SETUP=http://localhost:PORT2 CANOA_TEST_PORTAL_SETUP_USER=<the account of that one> \
//     CANOA_TEST_LIBRARY=<canoa_ffi> CANOA_TEST_HOST=<a built canoa, which prints the app's id for the comparison> \
//     flutter test integration_test/portal_sign_in_test.dart -d windows
//
// Without them the tests are skipped, and say so.
//
// What it shows: caney's screen over the app's HTTP client with a cookie jar signs in; the person's host is read from the portal's
// list; the app's own key (the Noise key of its home, as `canoa id` prints it) is turned away, then introduced (`POST /portal/pair`);
// and a session opens on the host through the portal's WebSocket, which proves the host's key and is proved in turn by the app's, and
// a message gets the scripted agent's answer. Another key, never introduced, gets no session. A sign-in that waits for a code hands
// its page to a browser with no cookies, which goes on with it.
import 'dart:io';

import 'package:caney/sign_in.dart' show SignInSetup;
import 'package:canoa/acp/connect.dart' show chatEndpoints, connectVerifiedAcp;
import 'package:canoa/auth/browser_peer.dart' show verifyBrowserPeer;
import 'package:canoa/auth/browser_peer_io.dart' show browserPeerBridge, localBrowserPeerId;
import 'package:canoa/auth/native_peer_bridge.dart';
import 'package:canoa/auth/peer_proof.dart' show PeerMethod;
import 'package:canoa/connect_dialog.dart';
import 'package:canoa/config/connection.dart';
import 'package:canoa_native/canoa_native.dart';
import 'package:canoa/served/portal_link.dart';
import 'package:canoa/served/portal_sign_in.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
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
  final setup = Platform.environment['CANOA_TEST_PORTAL_SETUP'];
  final setupUser = Platform.environment['CANOA_TEST_PORTAL_SETUP_USER'];
  final library = Platform.environment['CANOA_TEST_LIBRARY'];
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
    final appBridge = NativePeerBridge(() => CanoaNative.open(path: library == null ? null : File(library).absolute.path), home: appHome.path);
    browserPeerBridge = appBridge;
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

    // A session on the person's host, reached through the portal as the browser reaches it: the app's key is the one the host took.
    final scripted = host.entries.firstWhere((entry) => entry.name == 'Scripted');
    Future<String> said(String text) async {
      final agent = await connectVerifiedAcp(
        chatEndpoints(webSocket: scripted.url, preferWebTransport: false),
        expectedPeerId: host.peer,
        verifyPeer: (channel, expected) => verifyBrowserPeer(channel, expected, host.method),
        webSocketDialer: link.dialer,
      );
      try {
        final opened = await agent.openSession(cwd: Directory.systemTemp.path);
        final answer = StringBuffer();
        final listening = agent.updates.listen((update) {
          if (update.kind == 'agent_message_chunk') answer.write(update.text ?? '');
        });
        await agent.prompt(opened.id, text);
        await Future<void>.delayed(const Duration(milliseconds: 100));
        await listening.cancel();
        return answer.toString();
      } finally {
        await agent.close();
      }
    }

    await tester.runAsync(() async {
      expect(await link.session(host, localPeer: localBrowserPeerId).active(), isTrue);
      expect(await said('hello'), 'Renamed everywhere.', reason: 'the scripted agent\'s answer to the first prompt');

      // The host checks the key: one that was never introduced is turned away at the proof.
      final other = await Directory.systemTemp.createTemp('canoa-portal-other');
      addTearDown(() async {
        try {
          await other.delete(recursive: true);
        } on FileSystemException {
          // Windows may hold a file a moment longer.
        }
      });

      browserPeerBridge = NativePeerBridge(() => CanoaNative.open(path: library == null ? null : File(library).absolute.path), home: other.path);
      try {
        await expectLater(said('hello'), throwsA(anything));
      } finally {
        browserPeerBridge = appBridge;
      }
    });

    await tester.tap(find.byKey(const ValueKey('connection-add')));
    await tester.pumpAndSettle();
    expect(added.single.peer, peer, reason: 'the app can prove by the host\'s method now, so the person can add it');
    expect(added.single.method, host.method.id);
    PortalLinks.reset();
  }, skip: portal == null || user == null || password == null || canoa == null || library == null);

  testWidgets('Set up a code: the page a pending sign-in waits at is handed to a browser that has none of the app\'s cookies', (tester) async {
    await tester.runAsync(() async {
      final link = PortalLink.at(Uri.parse(setup!));
      addTearDown(link.close);
      final outcome = await link.signIn.submit({'method': 'password', 'user': setupUser!, 'password': password!});
      expect(outcome, isA<PortalNeedsStep>().having((step) => step.offer.setup, 'setup', SignInSetup.allowed));

      final handed = await link.signIn.handoff();
      expect(handed, isNotNull);
      expect(handed!.path, '/portal/factor');

      // A browser of this computer: no jar, no redirects followed, as the system's browser starts.
      final browser = http.Client();
      addTearDown(browser.close);
      Future<http.StreamedResponse> get(Uri address, {String? cookie}) {
        final request = http.Request('GET', address)..followRedirects = false;
        if (cookie != null) request.headers['cookie'] = cookie;
        return browser.send(request);
      }

      final plain = await http.Response.fromStream(await get(link.base.resolve('portal/factor')));
      expect(plain.statusCode, isNot(200), reason: 'with no cookie the page is not the person\'s');

      final carried = await get(handed);
      expect(carried.statusCode, 303);
      expect(carried.headers['location'], endsWith('/portal/factor'));
      final cookie = carried.headers['set-cookie']!.split(';').first;
      expect(cookie, startsWith('__Host-canoa-pending='));
      final page = await http.Response.fromStream(await get(link.base.resolve('portal/factor'), cookie: cookie));
      expect(page.statusCode, 200);
      expect(page.body, contains('portal/factor'));

      final again = await get(handed);
      expect(again.statusCode, 303);
      expect(again.headers['location'], endsWith('/portal/login'), reason: 'the string is good once');
      expect(again.headers['set-cookie'], isNull);
    });
  }, skip: setup == null || setupUser == null || password == null);
}
