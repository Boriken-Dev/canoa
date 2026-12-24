// Windows shows the app's notices, in the built app: Windows itself is asked what it holds after each step (its notification
// history, through Windows PowerShell), so the test fails when nothing was shown. The notices go out under an application id of the
// test's own, which it removes from the registry at the end; the app's own id and the person's choice for it are not touched.
//
//   flutter test integration_test/notification_test.dart -d windows
//
// One toast is on the screen for a few seconds, with the brand's mark beside "Notifier test". Choosing one is for a person.
import 'dart:io';

import 'package:caney/notify.dart' show AppNotifier;
import 'package:canoa/attention/notifier.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';

const _id = 'dev.boriken.canoa.notifier-test';
const _key = r'HKCU\Software\Classes\AppUserModelId\' '$_id';

/// How many notices of [_id] Windows holds.
Future<int> _held() async {
  final asked = await Process.run('powershell.exe', const [
    '-NoProfile', '-NonInteractive', '-Command',
    '[void][Windows.UI.Notifications.ToastNotificationManager,Windows.UI.Notifications,ContentType=WindowsRuntime]; '
        "@([Windows.UI.Notifications.ToastNotificationManager]::History.GetHistory('$_id')).Count",
  ]);
  expect(asked.exitCode, 0, reason: '${asked.stderr}');
  return int.parse('${asked.stdout}'.trim());
}

/// Waits until Windows holds [count], up to ten seconds: it takes a notice in after the call that showed it.
Future<void> _holds(int count, String after) async {
  var held = await _held();
  for (var tries = 0; held != count && tries < 20; tries++) {
    await Future<void>.delayed(const Duration(milliseconds: 500));
    held = await _held();
  }
  expect(held, count, reason: after);
}

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('Windows shows a notice with the brand\'s mark, replaces it, takes it back, and none is left after the app', (tester) async {
    await tester.runAsync(() async {
      final icon = await noticeAppIcon();
      expect(icon, isNotNull);
      final notifier = AppNotices(AppNotifier(appName: 'Notifier test', appId: _id, appIcon: icon));
      try {
        await notifier.initialize((_) {});
        expect(notifier.asks, isFalse, reason: 'Windows shows a notice without a question');
        await notifier.show(title: 'First', body: 'Of one conversation', sessionId: 'one');
        await _holds(1, 'shown');
        final row = await Process.run('reg.exe', const ['query', _key, '/v', 'IconUri']);
        expect('${row.stdout}', contains(icon!), reason: 'the icon Windows draws beside the name');
        await notifier.show(title: 'Second', body: 'Of the same conversation', sessionId: 'one');
        await notifier.show(title: 'Third', body: 'Of another', sessionId: 'two');
        await _holds(2, 'a second notice of one conversation replaces the first');
        notifier.withdraw('one');
        await _holds(1, 'taken back');
        notifier.dispose();
        await _holds(0, 'none is left once the app lets go');
      } finally {
        notifier.dispose();
        await Process.run('reg.exe', const ['delete', _key, '/f']);
      }
      debugPrint('NOTICES: shown, replaced, taken back and gone, by Windows\' own count');
    });
  }, skip: !Platform.isWindows, timeout: const Timeout(Duration(minutes: 5)));
}
