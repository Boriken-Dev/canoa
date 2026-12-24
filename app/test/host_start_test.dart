// The first load of a page whose portal stopped the person's host for being idle: the host starts with that request, which may
// answer 503 or fail before it is up, and the page waits for it and says so instead of opening the app unserved.
import 'package:canoa/acp/served_host.dart';
import 'package:canoa/served/host_start.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/host_list.dart';

final _base = Uri.parse('http://127.0.0.1:7800/');

final _list = hostList({
  'peer': 'sha256:${'a' * 64}',
  'method': 'noise',
  'entries': [
    {'name': 'claude', 'kind': 'agent', 'url': 'ws://127.0.0.1:7801'},
  ],
});

const _quick = HostWait(every: Duration(milliseconds: 1), upTo: Duration(milliseconds: 60), inPage: true);

void main() {
  group('loadServedHost', () {
    test('asks again on 503 until the host answers', () async {
      var asked = 0;
      var told = 0;
      final client = MockClient((_) async => ++asked <= 2 ? http.Response('', 503) : http.Response(_list, 200));
      final host = await loadServedHost(
        client: client, base: _base,
        wait: HostWait(every: const Duration(milliseconds: 1), inPage: true, starting: () => told++),
      );
      expect(host?.entries.single.name, 'claude');
      expect((asked, told), (3, 2));
    });

    test('a page asks again after a fetch that failed, and anything else does not', () async {
      var asked = 0;
      final failing = MockClient((_) async => ++asked <= 1 ? throw http.ClientException('cut') : http.Response(_list, 200));
      expect(await loadServedHost(client: failing, base: _base, wait: const HostWait(every: Duration(milliseconds: 1), inPage: true)), isNotNull);
      expect(asked, 2);

      asked = 0;
      final notAPage = MockClient((_) async => throw http.ClientException('refused'));
      expect(await loadServedHost(client: notAPage, base: _base, wait: const HostWait(every: Duration(milliseconds: 1), inPage: false)), isNull);
    });

    test('an extension page is no page a portal serves: its files are not asked for, and nothing waits for a host', () async {
      var asked = 0;
      final client = MockClient((_) async {
        asked++;
        throw http.ClientException('no such file');
      });
      final page = Uri.parse('chrome-extension://abcdefghijklmnopabcdefghijklmnop/ui/');
      expect(await loadServedHost(client: client, base: page, wait: _quick), isNull);
      expect(asked, 0);
    });

    test('a page that is not served by a canoa does not wait', () async {
      var asked = 0;
      final client = MockClient((_) async {
        asked++;
        return http.Response('not found', 404);
      });
      expect(await loadServedHost(client: client, base: _base, wait: _quick), isNull);
      expect(asked, 1);
    });

    test('a host that does not come up ends the wait, and a probe with no wait keeps null', () async {
      final client = MockClient((_) async => http.Response('', 503));
      await expectLater(loadServedHost(client: client, base: _base, wait: _quick), throwsA(isA<HostNotStarted>()));
      expect(await loadServedHost(client: client, base: _base), isNull);
    });
  });

  group('discoverServedStarting', () {
    testWidgets('shows the starting line while the host starts and ends in the served app', (tester) async {
      var asked = 0;
      final client = MockClient((_) async => ++asked <= 2 ? http.Response('', 503) : http.Response(_list, 200));
      final shown = <Widget>[];
      final served = await tester.runAsync(() => discoverServedStarting(
        show: shown.add, base: _base, client: client, wait: const HostWait(every: Duration(milliseconds: 5), inPage: true),
      ));
      expect(served, isNotNull);
      expect(served!.host.entries.single.name, 'claude');
      expect(shown, hasLength(1), reason: 'one screen, shown while the host starts');
      await tester.pumpWidget(shown.single);
      expect(find.text('Starting your host'), findsOneWidget);
      await served.close();
    });

    testWidgets('says the host is starting while the first request is held, and says nothing when it is answered at once', (tester) async {
      Future<List<Widget>> load(Duration answersAfter) async {
        final client = MockClient((_) async {
          await Future<void>.delayed(answersAfter);
          return http.Response(_list, 200);
        });
        final shown = <Widget>[];
        final served = await tester.runAsync(() => discoverServedStarting(
          show: shown.add, base: _base, client: client, wait: _quick, quiet: const Duration(milliseconds: 40),
        ));
        expect(served?.host.entries.single.name, 'claude');
        await served!.close();
        await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 60)));
        return shown;
      }

      final held = await load(const Duration(milliseconds: 200));
      expect(held, hasLength(1));
      await tester.pumpWidget(held.single);
      expect(find.text('Starting your host'), findsOneWidget);
      expect(await load(Duration.zero), isEmpty, reason: 'nor later, once the app is up');
    });

    testWidgets('a host that never comes up ends in the failure with Try again, which asks again', (tester) async {
      var up = false;
      final client = MockClient((_) async => up ? http.Response(_list, 200) : http.Response('', 503));
      final shown = <Widget>[];
      late final HostStartApp screen;
      final served = await tester.runAsync(() async {
        final result = discoverServedStarting(
          show: shown.add, base: _base, client: client, wait: const HostWait(every: Duration(milliseconds: 1), upTo: Duration(milliseconds: 40), inPage: true),
        );
        for (var tries = 0; tries < 100 && (shown.isEmpty || (shown.single as HostStartApp).phase.value != HostStartPhase.failed); tries++) {
          await Future<void>.delayed(const Duration(milliseconds: 10));
        }
        screen = shown.single as HostStartApp;
        expect(screen.phase.value, HostStartPhase.failed);
        up = true;
        screen.onRetry();
        return result;
      });
      expect(served?.host.entries.single.name, 'claude', reason: 'Try again asked again and found the host');
      expect(screen.phase.value, HostStartPhase.starting);
      await served!.close();
    });
  });

  group('HostStartApp', () {
    testWidgets('says the host is starting, then the failure with Try again', (tester) async {
      final phase = ValueNotifier(HostStartPhase.starting);
      var retried = 0;
      await tester.pumpWidget(HostStartApp(phase: phase, onRetry: () => retried++));
      expect(find.text('Starting your host'), findsOneWidget);
      expect(find.text('Try again'), findsNothing);
      phase.value = HostStartPhase.failed;
      await tester.pump();
      expect(find.text('Your host did not start. Try again.'), findsOneWidget);
      await tester.tap(find.text('Try again'));
      expect(retried, 1);
    });
  });
}
