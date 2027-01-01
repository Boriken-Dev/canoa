@TestOn('linux')
library;

import 'dart:async';
import 'dart:io';

import 'package:caney/notify.dart';
import 'package:caney/src/notify/linux_bus.dart';
import 'package:caney/src/notify/linux_notifier.dart';
import 'package:dbus/dbus.dart';
import 'package:flutter_test/flutter_test.dart';

import 'notify_linux_server.dart';

Future<void> _waitUntil(bool Function() condition) async {
  final deadline = DateTime.now().add(const Duration(seconds: 5));
  while (!condition()) {
    if (DateTime.now().isAfter(deadline)) {
      fail('Timed out waiting for D-Bus event.');
    }
    await Future<void>.delayed(const Duration(milliseconds: 10));
  }
}

void main() {
  final busAddress = Platform.environment['DBUS_SESSION_BUS_ADDRESS'];
  if (busAddress == null ||
      busAddress.isEmpty ||
      busAddress.startsWith('unix:path=/run/user/')) {
    throw StateError(
      'Run this test inside a private dbus-run-session, never the user session bus.',
    );
  }

  group('over a real private session bus', () {
    test(
      'nothing connects before ask or show, and no server is unavailable',
      () async {
        final n = AppNotifier(appName: 'Caney Test', appId: 'dev.caney.test');
        addTearDown(n.dispose);

        expect(n.leave.value, NotifyLeave.given);
        expect(await n.ask(), NotifyLeave.unavailable);
        expect(n.leave.value, NotifyLeave.unavailable);
        expect(n.lastProblem, isNotEmpty);
        expect(await n.show(const AppNotice(id: 'a', title: 'T')), isFalse);
        expect(n.lastProblem, isNotEmpty);
      },
    );

    test('leave without bus env or runtime socket is unavailable, and runtime bus socket works', () async {
      final absent = LinuxBus(
        environment: const {},
        socketExists: (_) => false,
      );
      final absentNotifier = LinuxNotifier(absent, appName: 'Caney Test');
      addTearDown(absentNotifier.dispose);
      expect(absentNotifier.leave.value, NotifyLeave.unavailable);

      final parsed = DBusAddress(busAddress);
      final socketPath = parsed.properties['path'];
      if (socketPath != null) {
        final runtimeDir = Directory.systemTemp.createTempSync('caney-bus-');
        addTearDown(() => runtimeDir.deleteSync(recursive: true));
        Link('${runtimeDir.path}/bus').createSync(socketPath);

        final runtimeBus = LinuxBus(
          environment: {'XDG_RUNTIME_DIR': runtimeDir.path},
        );
        final runtimeNotifier = LinuxNotifier(runtimeBus, appName: 'Runtime');
        addTearDown(runtimeNotifier.dispose);
        expect(runtimeNotifier.leave.value, NotifyLeave.given);
        expect(await runtimeNotifier.ask(), NotifyLeave.unavailable);
      }
    });

    test('show, replace, withdraw, ActionInvoked, ActivationToken, NotificationClosed, dispose', () async {
      final server = StandInNotificationsServer(
        client: DBusClient(DBusAddress(busAddress)),
      );
      await server.start();
      addTearDown(server.stop);

      final n = AppNotifier(appName: 'Caney Test', appId: 'dev.caney.test');
      addTearDown(n.dispose);

      expect(n.leave.value, NotifyLeave.given);
      expect(await n.ask(), NotifyLeave.given);
      expect(n.lastProblem, isNull);

      expect(
        await n.show(
          const AppNotice(
            id: 'job-1',
            title: 'Done',
            body: 'A & B <c>',
            silent: true,
          ),
        ),
        isTrue,
      );
      expect(server.calls, hasLength(1));
      final first = server.calls.single;
      expect(first.appName, 'Caney Test');
      expect(first.replacesId, 0);
      expect(first.summary, 'Done');
      expect(first.body, 'A &amp; B &lt;c&gt;');
      expect(first.actions, ['default', '']);
      expect(first.hints['desktop-entry'], 'dev.caney.test');
      expect(first.hints['suppress-sound'], isTrue);

      expect(
        await n.show(
          const AppNotice(id: 'job-1', title: 'Updated', body: 'Plain'),
        ),
        isTrue,
      );
      expect(server.calls, hasLength(2));
      expect(server.calls[1].replacesId, first.returnedId);

      final opened = <String>[];
      final sub = n.opened.listen(opened.add);
      addTearDown(sub.cancel);

      await server.sendActivationToken(first.returnedId, 'token-1');
      await server.sendActionInvoked(first.returnedId, 'default');
      await _waitUntil(() => opened.isNotEmpty);
      expect(opened, ['job-1']);
      await _waitUntil(() => server.closedIds.contains(first.returnedId));

      await server.sendActionInvoked(first.returnedId, 'default');
      await Future<void>.delayed(const Duration(milliseconds: 50));
      expect(opened, ['job-1']);

      expect(
        await n.show(const AppNotice(id: 'job-2', title: 'Second')),
        isTrue,
      );
      final secondId = server.calls.last.returnedId;
      await server.sendNotificationClosed(secondId);
      await Future<void>.delayed(const Duration(milliseconds: 50));
      await server.sendActionInvoked(secondId, 'default');
      await Future<void>.delayed(const Duration(milliseconds: 50));
      expect(opened, ['job-1']);

      expect(
        await n.show(const AppNotice(id: 'job-3', title: 'Third')),
        isTrue,
      );
      final thirdId = server.calls.last.returnedId;
      n.withdraw('job-3');
      await _waitUntil(() => server.closedIds.contains(thirdId));

      expect(
        await n.show(const AppNotice(id: 'job-4', title: 'Fourth')),
        isTrue,
      );
      final fourthId = server.calls.last.returnedId;
      n.dispose();
      await _waitUntil(() => server.closedIds.contains(fourthId));
    });

    test('mode with few capabilities omits body and actions', () async {
      final server = StandInNotificationsServer(
        client: DBusClient(DBusAddress(busAddress)),
        capabilities: const [],
      );
      await server.start();
      addTearDown(server.stop);

      final n = AppNotifier(appName: 'Caney Minimal');
      addTearDown(n.dispose);

      expect(
        await n.show(
          const AppNotice(id: 'a', title: 'Summary', body: 'Ignored'),
        ),
        isTrue,
      );
      expect(server.calls.single.body, '');
      expect(server.calls.single.actions, isEmpty);
      expect(server.calls.single.hints.containsKey('desktop-entry'), isFalse);
    });

    test(
      'server dies and comes back: drops old ids and re-reads capabilities',
      () async {
        final server1 = StandInNotificationsServer(
          client: DBusClient(DBusAddress(busAddress)),
          capabilities: const ['body'],
        );
        await server1.start();

        final server2 = StandInNotificationsServer(
          client: DBusClient(DBusAddress(busAddress)),
          capabilities: const ['actions', 'body', 'body-markup'],
        );
        addTearDown(server2.stop);

        final n = AppNotifier(appName: 'Caney Restart');
        addTearDown(n.dispose);

        expect(
          await n.show(const AppNotice(id: 'a', title: 'One', body: 'A & B')),
          isTrue,
        );
        expect(server1.calls.single.body, 'A & B');
        final oldId = server1.calls.single.returnedId;

        await server1.stop();
        await server2.start();
        // Let dbus-daemon deliver NameOwnerChanged before the next call.
        await Future<void>.delayed(const Duration(milliseconds: 50));

        final opened = <String>[];
        final sub = n.opened.listen(opened.add);
        addTearDown(sub.cancel);
        await server2.sendActionInvoked(oldId, 'default');
        await Future<void>.delayed(const Duration(milliseconds: 50));
        expect(opened, isEmpty);

        expect(
          await n.show(const AppNotice(id: 'a', title: 'Two', body: 'A & B')),
          isTrue,
        );
        expect(server2.calls.single.replacesId, 0);
        expect(server2.calls.single.body, 'A &amp; B');
        expect(server2.calls.single.actions, ['default', '']);
      },
    );

    test('unanswered call ends with failure after timeout', () async {
      final server = StandInNotificationsServer(
        client: DBusClient(DBusAddress(busAddress)),
      );
      await server.start();
      addTearDown(server.stop);

      final hold = Completer<void>();
      server.holdNextCapabilities = hold;
      addTearDown(() {
        if (!hold.isCompleted) hold.complete();
      });

      final bus = LinuxBus(timeout: const Duration(milliseconds: 300));
      final n = LinuxNotifier(bus, appName: 'Caney Timeout');
      addTearDown(n.dispose);

      expect(await n.show(const AppNotice(id: 'a', title: 'T')), isFalse);
      expect(n.lastProblem, isNotEmpty);
    });
  });
}
