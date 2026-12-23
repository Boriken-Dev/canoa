// The app's notices: each kind stays as long as a snack bar stood, an error until it is dismissed; the main window's frame draws the
// queue the app keeps above its navigator, and a window of the app's own draws its own.
import 'package:caney/shell.dart' show NoticeAction, NoticeKind, ShellNotices, ShellNoticesScope;
import 'package:canoa/l10n/app_text.dart';
import 'package:canoa/popout/item_windows.dart';
import 'package:canoa/session_store.dart';
import 'package:canoa/shell/canoa_layout.dart';
import 'package:canoa/shell/shell.dart';
import 'package:canoa/shell/window_notices.dart';
import 'package:canoa/theme/look.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/popout_windows.dart';

/// A window of the app's own over [child], with its notices.
Widget _window(Widget child, {String language = 'en'}) => MaterialApp(
  debugShowCheckedModeBanner: false,
  theme: themeFor(LookId.canoa, Brightness.dark),
  builder: (context, home) => AppTextHost(language: language, child: WindowNotices(child: home!)),
  home: Scaffold(body: child),
);

/// The queue of the window [tester] draws.
ShellNotices _notices(WidgetTester tester) => ShellNotices.of(tester.element(find.byKey(const Key('inside'))));

void main() {
  testWidgets('information goes after four seconds, a copy said done after two, one with an action after twenty, an error stays', (tester) async {
    await tester.pumpWidget(_window(const SizedBox(key: Key('inside'))));
    final notices = _notices(tester);
    notices.show('The host restarted.');
    await tester.pump();
    expect(find.text('The host restarted.'), findsOneWidget);
    await tester.pump(const Duration(milliseconds: 3900));
    expect(find.text('The host restarted.'), findsOneWidget);
    await tester.pump(const Duration(milliseconds: 200));
    expect(find.text('The host restarted.'), findsNothing);

    notices.show('Conversation copied as Markdown', kind: NoticeKind.success);
    await tester.pump(const Duration(milliseconds: 1900));
    expect(find.text('Conversation copied as Markdown'), findsOneWidget);
    await tester.pump(const Duration(milliseconds: 200));
    expect(find.text('Conversation copied as Markdown'), findsNothing);

    var restarted = 0;
    notices.show('The host reads that setting when it starts.', action: NoticeAction(label: 'Restart the host', onPressed: () => restarted++));
    await tester.pump(const Duration(seconds: 19));
    expect(find.text('Restart the host'), findsOneWidget);
    await tester.tap(find.text('Restart the host'));
    await tester.pump();
    expect(restarted, 1);
    expect(find.text('The host reads that setting when it starts.'), findsNothing, reason: 'the action took it away');

    notices.show('The host did not save that: disk full', kind: NoticeKind.error);
    await tester.pump(const Duration(minutes: 5));
    expect(find.text('The host did not save that: disk full'), findsOneWidget, reason: 'an error stays');
    await tester.tap(find.byTooltip('Dismiss'));
    await tester.pump();
    expect(find.text('The host did not save that: disk full'), findsNothing);
  });

  testWidgets('a notice says its kind and its dismiss button in Spanish', (tester) async {
    await tester.pumpWidget(_window(const SizedBox(key: Key('inside')), language: 'es'));
    _notices(tester).show('No se guardó', kind: NoticeKind.error);
    await tester.pump();
    expect(find.byTooltip('Descartar'), findsOneWidget);
    expect(find.bySemanticsLabel(RegExp('^Error')), findsOneWidget);
  });

  testWidgets('the main window\'s frame draws the queue the app keeps above its navigator, a dialog\'s notice too', (tester) async {
    final notices = canoaNotices();
    addTearDown(notices.dispose);
    final layout = CanoaLayout();
    addTearDown(layout.dispose);
    await tester.pumpWidget(MaterialApp(
      debugShowCheckedModeBanner: false,
      theme: themeFor(LookId.canoa, Brightness.dark),
      builder: (context, child) => AppTextHost(language: 'en', child: ShellNoticesScope(notices: notices, child: child!)),
      home: CanoaFrame(
        layout: layout,
        sections: [canoaSection(id: CanoaLayout.conversations, label: 'Conversations', main: const SizedBox(key: Key('main')))],
      ),
    ));
    await tester.pump();
    showDialog<void>(
      context: tester.element(find.byKey(const Key('main'))),
      builder: (context) => AlertDialog(content: TextButton(
        onPressed: () {
          ShellNotices.maybeOf(context)?.show('Could not remove ana: refused', kind: NoticeKind.error);
          Navigator.of(context).pop();
        },
        child: const Text('Remove'),
      )),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Remove'));
    await tester.pumpAndSettle();
    expect(notices.current?.text, 'Could not remove ana: refused');
    expect(find.text('Could not remove ana: refused'), findsOneWidget, reason: 'drawn by the frame');
  });

  testWidgets('a file or a terminal in a window of its own says what it has to say there, and not in the main window', (tester) async {
    final windows = FakeWindows(draw: true);
    final store = SessionStore();
    addTearDown(store.dispose);
    final items = ItemWindows(windows, store: store);
    addTearDown(items.dispose);
    final session = store.addProviderSession(title: 'ana', agent: 'Agent', peerId: 'local:a', remoteSessionId: 'r');
    await tester.pumpWidget(windows.host(_window(const SizedBox(key: Key('inside')))));
    await items.show(key: 'file', session: session.id, title: 'notes.txt', builder: (context) => const SizedBox(key: Key('in window')));
    await tester.pump();
    ShellNotices.of(tester.element(find.byKey(const Key('in window')))).show('Could not read notes.txt', kind: NoticeKind.error);
    await tester.pump();
    expect(find.descendant(of: find.byKey(const ValueKey('window-0')), matching: find.text('Could not read notes.txt')), findsOneWidget);
    expect(find.text('Could not read notes.txt'), findsOneWidget, reason: 'once, in the window');
    expect(_notices(tester).current, isNull, reason: 'the main window has nothing to say');
  });
}
