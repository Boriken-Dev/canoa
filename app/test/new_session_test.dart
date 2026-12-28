// Sources in Settings and a new session's empty view: a source added in Settings is offered, a preset that cannot run says
// what it needs, and a new session is in the list at once with nothing started.
import 'dart:io' show Directory;

import 'package:canoa/chat/new_session_view.dart';
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/session_store.dart';
import 'package:canoa/sources/sources.dart';
import 'package:file_selector_platform_interface/file_selector_platform_interface.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/app_fixture.dart';
import 'fixtures/store_fixtures.dart' show PlatformTolerant;
import 'fixtures/guatiao_fixture.dart';

Future<(SessionStore, Starts, CountedWorktrees, List<CanoaConfig>)> _app(
  WidgetTester tester, {
  CanoaConfig config = const CanoaConfig(agents: [scripted]),
  Set<String> missing = const {},
  Size size = const Size(1280, 800),
  Future<String?> Function()? pickFolder,
}) async {
  final store = SessionStore();
  final starts = Starts();
  final worktrees = CountedWorktrees();
  final written = await pumpApp(tester, store, config: config, missing: missing, size: size, pickFolder: pickFolder,
      linked: starts.open, worktrees: worktrees);
  return (store, starts, worktrees, written);
}

/// The operating system's folder dialog: it answers [chosen], null as when the person closes it.
final class _Folders extends FileSelectorPlatform {
  String? chosen;
  int asked = 0;

  @override
  Future<String?> getDirectoryPath({String? initialDirectory, String? confirmButtonText}) async {
    asked++;
    return chosen;
  }
}

/// The labels the source menu offers.
Future<List<String>> _offered(WidgetTester tester) async {
  await tester.tap(find.byKey(const Key('new-session-source')));
  await tester.pumpAndSettle();
  final labels = {
    for (final element in find.byWidgetPredicate((widget) => widget.key is ValueKey<String> &&
        (widget.key! as ValueKey<String>).value.startsWith('source ')).evaluate())
      (element.widget.key! as ValueKey<String>).value.substring('source '.length),
  }.toList();
  await tester.tapAt(const Offset(2, 2));
  await tester.pumpAndSettle();
  return labels;
}

Future<void> _openSources(WidgetTester tester) async {
  await tester.tap(find.byKey(const ValueKey('section settings')));
  await tester.pumpAndSettle();
  await tester.tap(find.byKey(const Key('settings-nav-sources')));
  await tester.pumpAndSettle();
}

bool _worktreeEnabled(WidgetTester tester) =>
    tester.widget<SegmentedButton<bool>>(find.byKey(const Key('new-session-place'))).segments.last.enabled;

void main() {
  setUpAll(() => goldenFileComparator = PlatformTolerant(Uri.file('${Directory.current.path}/test/new_session_test.dart')));

  test('hidden presets and attachment limits go into canoa.cfg and come back', () {
    const config = CanoaConfig(hiddenSources: {'Antigravity', 'Pi'}, pasteAsFile: 100, embedLimit: 2048);
    final read = CanoaConfig.parse(config.encode());
    expect(read.hiddenSources, {'Antigravity', 'Pi'});
    expect((read.pasteAsFile, read.embedLimit), (100, 2048));
    expect((const CanoaConfig().pasteAsFile, const CanoaConfig().embedLimit), (8000, 1024 * 1024));
    expect(() => CanoaConfig.parse('[sources]\nhidden = [1]\n'), throwsFormatException);
    expect(CanoaConfig.parse('[sources]\nother = true\n').encode(), contains('other = true'), reason: 'a key it does not know is kept');
    expect(() => CanoaConfig.parse('[attachments]\nembed_limit = -1\n'), throwsFormatException);
  });

  test('a source that cannot run says what it needs, found or not', () {
    const check = SourceCheck(found: {'claude': r'C:\tools\claude.exe'}, missing: ['npx']);
    expect(check.ready, isFalse);
    expect(
      check.describe('Claude', needs: const ['npx', 'claude']),
      r'Claude needs npx and claude on PATH: found claude at C:\tools\claude.exe; npx was not found. '
      'Install what is missing, or start Canoa where PATH finds it.',
    );
    expect(const SourceCheck(found: {'x': '/x'}).describe('X'), isNull);
  });

  testForm('a command source added in Settings is saved to canoa.cfg and offered for a new session', (tester) async {
    final (_, _, _, written) = await _app(tester, config: const CanoaConfig(), size: const Size(1280, 1400));
    await _openSources(tester);
    await tester.enterText(find.byKey(const Key('form-field-name')), 'Mine');
    await tester.enterText(find.byKey(const Key('form-field-program')), 'my-agent');
    await tester.enterText(find.byKey(const Key('form-field-args')), '--acp\na b');
    await tester.ensureVisible(find.byKey(const Key('source-add')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('source-add')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('source-row Mine')), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('section conversations')));
    await tester.pumpAndSettle();
    final mine = written.last.agents.single;
    expect([mine.label, mine.program, ...mine.args], ['Mine', 'my-agent', '--acp', 'a b']);

    await newSession(tester);
    expect(await _offered(tester), containsAll(['Claude', 'Codex', 'Antigravity', 'Grok', 'Pi', 'Mine']));
  });

  testWidgets('a preset hidden in Settings is not offered', (tester) async {
    final (_, _, _, written) = await _app(tester, size: const Size(1280, 1400));
    await _openSources(tester);
    await tester.ensureVisible(find.byKey(const Key('source-offered Antigravity')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('source-offered Antigravity')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('section conversations')));
    await tester.pumpAndSettle();
    expect(written.last.hiddenSources, {'Antigravity'});
    await newSession(tester);
    final offered = await _offered(tester);
    expect(offered, isNot(contains('Antigravity')));
    expect(offered, containsAll(['Claude', 'Codex', 'Grok', 'Pi', 'Scripted']));
  });

  testWidgets('a missing agent stays in Settings and is omitted from the new-session choices', (tester) async {
    await _app(tester, missing: {'claude'}, size: const Size(1280, 1400));
    await _openSources(tester);
    await tester.tap(find.byKey(const Key('source-row Claude')));
    await tester.pumpAndSettle();
    expect(find.text('Needs claude'), findsOneWidget, reason: 'the list says what it lacks in a line');
    expect(find.text('Claude needs claude on PATH: claude was not found. '
        'Install what is missing, or start Canoa where PATH finds it.'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('section conversations')));
    await tester.pumpAndSettle();

    await newSession(tester);
    final offered = await _offered(tester);
    expect(offered, contains('Codex'));
    expect(offered, isNot(contains('Claude')));
  });

  testWidgets('with no Node on this computer Claude, Codex and Pi are ready, and Pi needs only pi', (tester) async {
    await _app(tester, missing: {'node', 'npx'}, size: const Size(1280, 1400));
    await newSession(tester);
    await tester.tap(find.byKey(const Key('new-session-source')));
    await tester.pumpAndSettle();
    for (final label in ['Claude', 'Codex', 'Pi']) {
      expect(find.descendant(of: find.byKey(Key('source $label')), matching: find.textContaining('Needs')), findsNothing,
          reason: label);
    }
  });

  testWidgets('Pi is absent from the picker until its program is found', (tester) async {
    await _app(tester, missing: {'pi'}, size: const Size(1280, 1400));
    await newSession(tester);
    await tester.tap(find.byKey(const Key('new-session-source')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('source Pi')), findsNothing);
  });

  testWidgets('a new session has no row until Send, with no agent started and no worktree made', (tester) async {
    final (store, starts, worktrees, _) = await _app(tester);
    await newSession(tester);
    expect(find.byType(NewSessionView), findsOneWidget);
    await chooseSource(tester, 'Scripted');
    await openFolder(tester);
    expect(_worktreeEnabled(tester), isTrue, reason: '/work/repo is in a git repository');
    await tester.tap(find.text('Worktree'));
    await tester.pumpAndSettle();
    // Real input and output gets its chance, which a start would need.
    await settle(tester, 300);

    final session = store.sessions.single;
    expect(session.status, SessionStatus.draft);
    expect((session.agent, session.cwd, session.wantsWorktree), ('Scripted', '/work/repo', true));
    expect(session.worktree, isNull);
    expect(session.remoteSessionId, isNull);
    expect(starts.opened, isEmpty, reason: 'no process before the first message');
    expect(worktrees.made, isEmpty, reason: 'no worktree before the first message');
    expect(store.listed, isEmpty, reason: 'a page of choices, not a session, until Send');
    expect(find.descendant(of: find.byType(ListTile), matching: find.text('New')), findsNothing);
  });

  testWidgets('Worktree can be chosen only for a folder in a git repository', (tester) async {
    await _app(tester, pickFolder: () async => '/work/plain');
    await newSession(tester);
    await openFolder(tester);
    expect(_worktreeEnabled(tester), isFalse);
  });

  testWidgets('the system folder dialog gives the new session its folder, and closing it changes nothing', (tester) async {
    final before = FileSelectorPlatform.instance;
    final folders = _Folders()..chosen = '/work/chosen/repo';
    FileSelectorPlatform.instance = folders;
    addTearDown(() => FileSelectorPlatform.instance = before);
    final store = SessionStore();
    await pumpApp(tester, store, systemFolders: true);
    await newSession(tester);

    Future<void> ask() async {
      if (find.byKey(const Key('new-session-folder')).evaluate().isEmpty) await chooseWorkspace(tester);
      await tester.tap(find.byKey(const Key('new-session-folder')));
      await frames(tester);
      await tester.tap(find.byKey(const Key('new-session-native')));
      await frames(tester);
    }

    await ask();
    expect(folders.asked, 1);
    expect(store.sessions.single.cwd, '/work/chosen/repo');

    folders.chosen = null;
    await ask();
    expect(folders.asked, 2);
    expect(store.sessions.single.cwd, '/work/chosen/repo');
  });

  testWidgets('a new session closed before its first message leaves nothing', (tester) async {
    final (store, starts, worktrees, _) = await _app(tester);
    await newSession(tester);
    expect(find.byTooltip('Close conversation'), findsNothing, reason: 'the start screen has no header, title or close button');
    await store.close(store.selected!);
    await tester.pumpAndSettle();
    expect(store.listed, isEmpty);
    expect(store.sessions.single.isDraft, isTrue, reason: 'the window lands on a fresh page of choices');
    expect(starts.opened, isEmpty);
    expect(worktrees.made, isEmpty);
  });

  testWidgets('Ctrl+N and the palette show the page of choices already waiting, with what was written, never a second', (tester) async {
    final (store, _, _, _) = await _app(tester);
    await newSession(tester);
    await chooseSource(tester, 'Scripted');
    await openFolder(tester);
    await tester.enterText(find.byType(TextField), 'Something to keep');
    await tester.pumpAndSettle();

    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyN);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();
    expect(store.sessions, hasLength(1));
    expect(find.widgetWithText(TextField, 'Something to keep'), findsOneWidget);
    expect(find.descendant(of: find.byKey(const Key('new-session-source')), matching: find.text('Scripted')), findsOneWidget);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyK);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();
    await tester.tap(find.text('New session').last);
    await tester.pumpAndSettle();
    expect(store.sessions, hasLength(1), reason: 'the waiting page is shown again rather than another made');
  });

  testWidgets('a waiting page switched to Workspace offers the folder chosen last, one click away', (tester) async {
    final (store, _, _, _) = await _app(tester);
    await newSession(tester);
    await chooseSource(tester, 'Scripted');
    await openFolder(tester);
    expect(store.selected?.cwd, '/work/repo');
    // Back to a chat and to Workspace again: the folder chosen last is in the menu without browsing.
    await tester.tap(find.descendant(of: find.byKey(const Key('new-session-kind')), matching: find.text('Chat')));
    await frames(tester);
    await chooseWorkspace(tester);
    expect(await menuOf(tester, 'new-session-folder'), contains('/work/repo'), reason: 'one click away');
    expect(store.sessions, hasLength(1));
  });

  for (final (label, size) in [('phone', const Size(390, 844)), ('desktop', const Size(1280, 800))]) {
    testWidgets('a new session draws at $label width with nothing overflowing', (tester) async {
      await _app(tester, size: size);
      await newSession(tester);
      await chooseSource(tester, 'Scripted');
      await openFolder(tester);
      expect(tester.takeException(), isNull);
      await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/new_session_$label.png'));
    });

    testWidgets('the centred box of a new session keeps +, the text and the microphone on one row, at $label width', (tester) async {
      await _app(tester, size: size);
      await newSession(tester);
      await chooseSource(tester, 'Scripted');
      final plus = tester.getRect(find.byKey(const Key('composer-plus')));
      final field = tester.getRect(find.byType(TextField).last);
      final mic = tester.getRect(find.byKey(const Key('dictate')));
      final box = tester.getRect(find.byKey(const Key('composer')));
      expect(box.height, lessThan(112), reason: 'the welcome box is one line until something is attached');
      expect((field.center.dy - plus.center.dy).abs(), lessThan(12), reason: '+ is beside the text, not on a row of its own');
      expect((field.center.dy - mic.center.dy).abs(), lessThan(14), reason: 'the microphone is beside the text');
      expect(plus.right, lessThanOrEqualTo(field.left + 1));
      expect(mic.left, greaterThanOrEqualTo(field.right - 1));
      expect(box.bottom - field.bottom, lessThan(16), reason: 'on the bottom line');
    });
  }
}
