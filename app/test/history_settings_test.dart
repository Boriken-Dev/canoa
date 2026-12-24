// Settings' History page over a scripted host: where sessions are kept and what the host holds there, the recording switch and
// limits, a draft place tried before it is chosen, sessions brought in from and copied to other places, and deleted after asking.
@Timeout(Duration(minutes: 3))
library;

import 'dart:io';

import 'package:canoa/desktop/control_client.dart' show ControlFailed;
import 'package:canoa/settings/history_settings.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/settings_fixture.dart';
import 'fixtures/store_fixtures.dart';
import 'fixtures/guatiao_fixture.dart';

const _refusal = "this key has no config.read grant: add it to this key's grants under [host.control] in canoa.cfg, or mark the key as your own device (Settings, Hosting, Paired keys, or `canoa own`)";

/// A host that keeps `[host.history]` and answers `history/stores`, `history/sessions`, `history/test`, `history/copy`,
/// `history/delete` and `config/change`.
final class ScriptedHistory {
  ScriptedHistory({this.deny = false, this.testFails, this.copyFails = false});

  final bool deny;
  final String? testFails;
  final bool copyFails;
  bool record = true;
  final limits = <String, int>{'max_session_bytes': 16 << 20, 'max_total_bytes': 1 << 30, 'max_sessions': 1000, 'attachment_bytes': 64 << 10};
  final sessions = <Map<String, Object?>>[
    {'id': 'one', 'entry': 'Claude', 'session': 'a', 'harness': 'claude', 'title': 'Fix the build', 'cwd': '/work', 'updated': 2000, 'bytes': 2048, 'turns': 2},
    {'id': 'two', 'entry': 'Claude', 'session': 'b', 'harness': 'claude', 'title': 'Add a test', 'cwd': '/work', 'updated': 1000, 'bytes': 512, 'turns': 1},
  ];
  final calls = <(String, Map<String, Object?>)>[];

  List<Map<String, Object?>> get writes => [
    for (final call in calls)
      if (call.$1 == 'config/change') for (final op in call.$2['ops']! as List) (op as Map).cast<String, Object?>(),
  ];

  List<(String, Map<String, Object?>)> called(String method) => [
    for (final call in calls)
      if (call.$1 == method) call,
  ];

  static const _form = {'type': 'object', 'properties': {'path': {'type': ['string', 'null'], 'title': 'File'}}};

  Future<Object?> call(String method, Map<String, Object?> params) async {
    calls.add((method, params));
    if (deny) throw ControlFailed(-32001, _refusal);
    switch (method) {
      case 'history/stores':
        return {
          'recording': record,
          'writable': true,
          'notice': null,
          'primary': 'local',
          'settings': {'record': record, ...limits},
          'stores': [
            {'name': 'local', 'primary': true, 'provider': 'sqlite', 'enabled': true, 'configured': true, 'title': 'SQLite', 'location': 'A file in the home folder.', 'access': 'read_write', 'status': 'open', 'sessions': sessions.length, 'bytes': 4096},
            {'name': 'backup', 'primary': false, 'provider': 'history_files', 'enabled': true, 'configured': true, 'title': 'Session files', 'location': 'A folder of .jsonl files.', 'access': 'read_write', 'foreign': true, 'status': 'open', 'sessions': 3, 'bytes': 9000},
            {'name': 'old', 'primary': false, 'provider': 'sqlite', 'enabled': true, 'configured': true, 'title': 'SQLite', 'location': '', 'access': 'read_write', 'status': 'unavailable', 'why': 'the database file is not there'},
          ],
          'providers': [
            {'id': 'sqlite', 'title': 'SQLite', 'summary': 'One file', 'location': 'A file in the home folder.', 'access': 'read_write', 'foreign': false, 'schema': _form, 'form': <String, Object?>{}},
            {'id': 'history_files', 'title': 'Session files', 'summary': 'A folder', 'location': 'Files.', 'access': 'read_write', 'foreign': true, 'schema': _form, 'form': <String, Object?>{}},
          ],
        };
      case 'history/sessions':
        final text = params['text'] as String?;
        return {
          'sessions': [
            for (final each in sessions)
              if (text == null || (each['title']! as String).toLowerCase().contains(text.toLowerCase())) each,
          ],
          'next': null,
        };
      case 'history/test':
        return testFails == null ? {'ok': true, 'millis': 12} : {'ok': false, 'why': testFails};
      case 'history/copy':
        if (copyFails) throw ControlFailed(-32002, 'the database file is read-only');
        return {
          'imported': [for (final id in (params['sessions'] as List<Object?>? ?? const ['x', 'y'])) {'id': id, 'title': id}],
          'skipped': <Object?>[],
          'failed': <Object?>[],
        };
      case 'history/delete':
        final gone = (params['sessions']! as List).cast<String>();
        sessions.removeWhere((each) => gone.contains(each['id']));
        return {'deleted': gone, 'missing': <Object?>[]};
      case 'config/change':
        for (final op in params['ops']! as List) {
          final path = ((op as Map)['path'] as List).cast<String>();
          if (path.last == 'record') record = op['value'] as bool;
          if (limits.containsKey(path.last)) limits[path.last] = op['value'] as int;
        }
        return {'revision': 'r', 'restart': true};
    }
    throw ControlFailed(-32601, 'no method $method');
  }
}

void main() {
  setUpAll(() => goldenFileComparator = PlatformTolerant(Uri.file('${Directory.current.path}/test/history_settings_test.dart')));

  group('the controller', () {
    test('reads the places, the providers and the recording settings', () async {
      final host = ScriptedHistory();
      final settings = HistorySettings(host.call);
      await settings.load();
      expect(settings.primary?.name, 'local');
      expect(settings.others.map((place) => place.name), ['backup', 'old']);
      expect(settings.others.last.open, isFalse);
      expect(settings.others.last.why, 'the database file is not there');
      expect(settings.choosable.map((provider) => provider.id), ['sqlite'], reason: 'a folder of files presents another program\'s rows and is not where sessions are kept');
      expect(settings.maxSessions, 1000);
      expect(settings.recording, isTrue);
      settings.dispose();
    });

    test('a key that may not read it says so and lists nothing', () async {
      final settings = HistorySettings(ScriptedHistory(deny: true).call);
      await settings.load();
      expect(settings.places, isEmpty);
      expect(settings.problem, _refusal, reason: 'the host words, never a guess at who may');
      settings.dispose();
    });

    test('moving the sessions copies them to the draft first, and writes nothing when the copy fails', () async {
      final host = ScriptedHistory();
      final settings = HistorySettings(host.call);
      await settings.load();
      final done = await settings.usePlace('sqlite', {'path': 'D:/s.sqlite3'}, move: true);
      expect(done.problem, isNull);
      expect(done.copied?.imported, 2);
      expect(host.called('history/copy').single.$2, {'from': 'local', 'to': {'provider': 'sqlite', 'settings': {'path': 'D:/s.sqlite3'}}});
      expect(host.writes.map((op) => op['path']), [['host', 'history', 'stores', 'sqlite'], ['host', 'history', 'store']]);
      expect(host.writes.last['value'], 'sqlite');
      expect(settings.restartPending, isTrue);

      final failing = ScriptedHistory(copyFails: true);
      final other = HistorySettings(failing.call);
      await other.load();
      final refused = await other.usePlace('sqlite', const {}, move: true);
      expect(refused.problem, contains('read-only'));
      expect(failing.writes, isEmpty, reason: 'the place is not chosen when the sessions did not go there');
      settings.dispose();
      other.dispose();
    });
  });

  group('the page', () {
    Future<(ScriptedHistory, HistorySettings)> open(WidgetTester tester, {ScriptedHistory? host, Future<bool> Function()? restart}) async {
      final scripted = host ?? ScriptedHistory();
      final settings = HistorySettings(scripted.call, restart: restart);
      await openSettings(tester, section: 'history', size: const Size(1100, 3200), history: settings);
      await tester.pumpAndSettle();
      return (scripted, settings);
    }

    testWidgets('shows where sessions are kept, with what is there, and the other places', (tester) async {
      await open(tester);
      expect(find.text('SQLite'), findsWidgets);
      expect(find.textContaining('2 sessions, 4.0 KiB'), findsOneWidget);
      expect(find.byKey(const Key('history-place-backup')), findsOneWidget);
      expect(find.textContaining('3 sessions, 8.8 KiB'), findsOneWidget);
      expect(find.textContaining('Not open: the database file is not there'), findsOneWidget);
      expect(tester.widget<TextButton>(find.byKey(const Key('history-bring-old'))).onPressed, isNull, reason: 'a place that is not open has nothing to bring in');
    });

    testWidgets('the recording switch and a limit are written to canoa.cfg', (tester) async {
      final (host, _) = await open(tester);
      await tester.tap(find.byType(Switch).first);
      await tester.pumpAndSettle();
      expect(host.writes.single, {'path': ['host', 'history', 'record'], 'value': false});
      expect(find.byKey(const Key('history-restart-note')), findsOneWidget);
      await tester.enterText(find.byKey(const ValueKey('history-limit-max_sessions')), '50');
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
      expect(host.writes.last, {'path': ['host', 'history', 'max_sessions'], 'value': 50});
      await tester.enterText(find.byKey(const ValueKey('history-limit-max_session_bytes')), '32');
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
      expect(host.writes.last, {'path': ['host', 'history', 'max_session_bytes'], 'value': 32 << 20}, reason: 'shown in MiB, kept in bytes');
      await tester.enterText(find.byKey(const ValueKey('history-limit-attachment_bytes')), '128');
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
      expect(host.writes.last, {'path': ['host', 'history', 'attachment_bytes'], 'value': 128 << 10}, reason: 'shown in KiB, kept in bytes');
    });

    testWidgets('a place is tried from its row and the host says how it went', (tester) async {
      final (host, _) = await open(tester);
      await tester.tap(find.byKey(const Key('history-test-backup')));
      await tester.pumpAndSettle();
      expect(host.called('history/test').single.$2, {'name': 'backup'});
      expect(find.textContaining('a sample session was written and read back in 12 ms'), findsOneWidget);
    });

    testWidgets('bringing a place in copies it into the store', (tester) async {
      final (host, _) = await open(tester);
      await tester.tap(find.byKey(const Key('history-bring-backup')));
      await tester.pumpAndSettle();
      expect(host.called('history/copy').single.$2, {'from': 'backup', 'to': 'local'});
      expect(find.textContaining('2 copied'), findsOneWidget);
    });

    testWidgets('chosen sessions are copied to a place, and deleted only after asking', (tester) async {
      final (host, _) = await open(tester);
      expect(tester.widget<FilledButton>(find.byKey(const Key('history-copy'))).onPressed, isNull);
      expect(tester.widget<OutlinedButton>(find.byKey(const Key('history-delete'))).onPressed, isNull);
      await tester.tap(find.byKey(const Key('history-session-one')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('history-copy-to')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('backup').last);
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('history-copy')));
      await tester.pumpAndSettle();
      expect(host.called('history/copy').single.$2, {'from': 'local', 'to': 'backup', 'sessions': ['one']});

      await tester.tap(find.byKey(const Key('history-delete')));
      await tester.pumpAndSettle();
      expect(host.called('history/delete'), isEmpty, reason: 'asks first');
      await tester.tap(find.byKey(const Key('history-delete-cancel')));
      await tester.pumpAndSettle();
      expect(host.called('history/delete'), isEmpty);
      await tester.tap(find.byKey(const Key('history-delete')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('history-delete-confirm')));
      await tester.pumpAndSettle();
      expect(host.called('history/delete').single.$2, {'sessions': ['one']});
      expect(find.byKey(const Key('history-session-one')), findsNothing);
      expect(find.byKey(const Key('history-session-two')), findsOneWidget);
    });

    testWidgets('the list narrows by title', (tester) async {
      await open(tester);
      await tester.enterText(find.byKey(const Key('history-filter')), 'test');
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('history-session-one')), findsNothing);
      expect(find.byKey(const Key('history-session-two')), findsOneWidget);
    });

    testForm('changing where sessions are kept tries the draft first and moves the sessions', (tester) async {
      final (host, settings) = await open(tester);
      await tester.tap(find.byKey(const Key('history-change')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('history-new-location')), findsOneWidget);
      await tester.tap(find.byKey(const Key('history-new-test')));
      await tester.pumpAndSettle();
      expect(host.called('history/test').single.$2['provider'], 'sqlite');
      expect(find.byKey(const Key('history-new-tested')), findsOneWidget);
      expect(host.writes, isEmpty, reason: 'a test saves nothing');
      await tester.tap(find.byKey(const Key('history-new-use')));
      await tester.pumpAndSettle();
      expect(host.called('history/copy').single.$2['from'], 'local');
      expect(host.writes.map((op) => op['path']), [['host', 'history', 'stores', 'sqlite'], ['host', 'history', 'store']]);
      expect(settings.restartPending, isTrue);
    });

    testForm('a draft that does not work says why and is not used', (tester) async {
      final (host, _) = await open(tester, host: ScriptedHistory(testFails: 'the folder is read-only'));
      await tester.tap(find.byKey(const Key('history-change')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('history-new-test')));
      await tester.pumpAndSettle();
      expect(find.textContaining('the folder is read-only'), findsOneWidget);
      expect(host.writes, isEmpty);
    });
  });

  for (final (label, size) in [('desktop', const Size(1280, 1500)), ('phone', const Size(390, 3600))]) {
    testWidgets('golden at $label width', (tester) async {
      final settings = HistorySettings(ScriptedHistory().call);
      await openSettings(tester, section: 'history', size: size, history: settings);
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/history_$label.png'));
    });
  }
}
