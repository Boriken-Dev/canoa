// The host's notices shown through caney's AppNotifier: under the conversation's id, chosen to open that conversation in the window
// that holds it, asked for only in the person's click, and taken back with the notifier before the app exits. A stand-in plays
// caney's notifier, so nothing is shown on this machine.
import 'dart:async';
import 'dart:io' show Platform;

import 'package:canoa/attention/notifier.dart';
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/desktop/desktop_shell.dart';
import 'package:canoa/session_store.dart';
import 'package:caney/notify.dart';
import 'package:caney/one_app.dart';
import 'package:caney/testing.dart' show TestOneApp;
import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/app_fixture.dart';
import 'fixtures/popout_windows.dart';
import 'fixtures/scripted_agent.dart';

/// caney's notifier as a test has it: what was shown, withdrawn and asked, and a click the test makes.
final class _Caney implements AppNotifier {
  final _leave = ValueNotifier(NotifyLeave.given);
  final _clicks = StreamController<String>.broadcast();
  final shown = <AppNotice>[];
  final withdrawn = <String>[];
  NotifyLeave answer = NotifyLeave.given;
  String? problem;
  int asked = 0;
  bool disposed = false;

  void click(String id) => _clicks.add(id);

  @override
  ValueListenable<NotifyLeave> get leave => _leave;

  @override
  Future<NotifyLeave> ask() async {
    asked++;
    return _leave.value = answer;
  }

  @override
  Future<bool> show(AppNotice notice) async {
    if (disposed || _leave.value != NotifyLeave.given) return false;
    shown.add(notice);
    return true;
  }

  @override
  void withdraw(String id) => withdrawn.add(id);

  @override
  Stream<String> get opened => _clicks.stream;

  @override
  String? get lastProblem => problem;

  @override
  void dispose() {
    disposed = true;
    unawaited(_clicks.close());
  }
}

/// The desktop's window and tray, as far as the notices reach them: what brought the main window forward, and the quit.
final class _Shell implements DesktopShell {
  int opened = 0;

  @override
  Future<void> Function()? lastWork;
  @override
  set window(Object? window) {}
  @override
  bool get isDesktop => true;
  @override
  Future<void> open() async => opened++;
  @override
  Future<void> update(CanoaConfig config) async {}
  @override
  Future<void> showWaiting(int count) async {}
  @override
  Future<String?> setStartAtLogin(bool on) async => 'no';
  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

Future<void> _settle(WidgetTester tester) async {
  await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 30)));
  await tester.pump();
  await tester.pump();
}

void main() {
  test('the app\'s id for its notices is its name, the one its notices had before, where Windows takes it', () {
    expect(noticeAppId('Canoa'), 'Canoa');
    expect(noticeAppId('My Canoa'), 'MyCanoa');
    expect(noticeAppId('???'), isNull);
    expect(noticeAppId('a' * 200), hasLength(128));
  });

  test('the icon Windows shows beside the notices is given to caney\'s notifier, and only Windows takes one', () {
    expect(() => platformNotifier(appIcon: 'icon.ico'), Platform.isWindows ? throwsArgumentError : returnsNormally,
        reason: 'caney asks for an absolute path, which is what the app writes');
    expect(platformNotifier(appIcon: Platform.isWindows ? r'C:\icons\mark.ico' : null), isNotNull);
  });

  group('over caney\'s notifier', () {
    test('a notice is shown under its conversation\'s id, so a newer one for it replaces it', () async {
      final caney = _Caney();
      final notices = AppNotices(caney, asks: false);
      await notices.show(title: 'Fix the build', body: 'Claude finished its turn', sessionId: 'local-1');
      await notices.show(title: 'Fix the build', body: 'Claude asks a question', sessionId: 'local-1');
      expect(caney.shown, const [
        AppNotice(id: 'local-1', title: 'Fix the build', body: 'Claude finished its turn'),
        AppNotice(id: 'local-1', title: 'Fix the build', body: 'Claude asks a question'),
      ]);
      expect(caney.asked, 0, reason: 'showing never asks');
      notices.withdraw('local-1');
      expect(caney.withdrawn, ['local-1']);
    });

    test('a notice chosen gives its conversation', () async {
      final caney = _Caney();
      final notices = AppNotices(caney, asks: false);
      final chosen = <String>[];
      await notices.initialize(chosen.add);
      caney.click('local-1');
      await Future<void>.delayed(Duration.zero);
      expect(chosen, ['local-1']);
    });

    test('asking: given, or refused with the platform\'s words, and a refused platform shows nothing', () async {
      final caney = _Caney()..answer = NotifyLeave.refused;
      final notices = AppNotices(caney, asks: true);
      expect(notices.asks, isTrue);
      caney.problem = 'Notifications are off for this app in System Settings.';
      expect(await notices.requestPermission(), isFalse);
      expect(notices.problem, 'Notifications are off for this app in System Settings.');
      await notices.show(title: 'Fix the build', body: 'Claude finished its turn', sessionId: 'local-1');
      expect(caney.shown, isEmpty);
      caney.answer = NotifyLeave.given;
      expect(await notices.requestPermission(), isTrue);
      expect(caney.asked, 2);
    });

    test('dispose disposes caney\'s notifier, and nothing is shown or asked afterwards', () async {
      final caney = _Caney();
      final notices = AppNotices(caney, asks: true);
      notices.dispose();
      expect(caney.disposed, isTrue);
      await notices.show(title: 'Fix the build', body: 'x', sessionId: 'local-1');
      expect(await notices.requestPermission(), isFalse);
      expect(caney.shown, isEmpty);
      expect(caney.asked, 0);
      notices.dispose();
    });
  });

  group('in the app', () {
    testWidgets('quitting takes back the notices before the app exits', (tester) async {
      final caney = _Caney();
      final shell = _Shell();
      await pumpApp(tester, SessionStore(), shell: shell, notifier: AppNotices(caney, asks: false));
      expect(shell.lastWork, isNotNull);
      await tester.runAsync(() => shell.lastWork!());
      expect(caney.disposed, isTrue);
    });

    testWidgets('a notice chosen opens its conversation in the window of its own that holds it, brought forward', (tester) async {
      final store = SessionStore();
      final session = await tester.runAsync(() => ScriptedAgent().start(store)) as ChatSession;
      final caney = _Caney();
      final shell = _Shell();
      final windows = FakeWindows();
      await pumpApp(tester, store, shell: shell, popoutWindows: windows, notifier: AppNotices(caney, asks: false));
      await tester.tap(find.byTooltip('Open in new window'));
      await _settle(tester);
      final window = windows.opened.single;
      final before = window.focused;

      caney.click(session.id);
      await _settle(tester);
      expect(window.focused, before + 1, reason: 'the window that holds it is brought forward');
      expect(shell.opened, 0, reason: 'not the main window in front of it');
    });

    testWidgets('a notice chosen for a conversation of the main window selects it there and brings the window forward', (tester) async {
      final store = SessionStore();
      final first = await tester.runAsync(() => ScriptedAgent().start(store)) as ChatSession;
      await tester.runAsync(() => ScriptedAgent().start(store));
      final caney = _Caney();
      final shell = _Shell();
      await pumpApp(tester, store, shell: shell, notifier: AppNotices(caney, asks: false));
      expect(store.selectedId, isNot(first.id));

      caney.click(first.id);
      await _settle(tester);
      expect(store.selectedId, first.id);
      expect(shell.opened, 1);
    });

    testWidgets('a second start brings the window forward, and one that asks for no window raises nothing', (tester) async {
      final system = TestOneApp();
      addTearDown(system.dispose);
      final first = await OneApp.claim(app: 'dev.example.app') as OneAppFirst;
      final shell = _Shell();
      await pumpApp(tester, SessionStore(), shell: shell, starts: first.starts);

      // What the later start is told: the app takes it, so that start ends.
      Future<OneAppAnswer?> started(List<String> args) async {
        OneAppAnswer? answer;
        unawaited(system.start(args).then((given) => answer = given));
        await _settle(tester);
        return answer;
      }

      expect(await started(const []), isA<OneAppHandedOver>());
      expect(shell.opened, 1);
      expect(await started(const ['--background']), isA<OneAppHandedOver>(), reason: 'it ends all the same');
      expect(shell.opened, 1);
    });
  });
}
