// Settings > Roles: the host's roles with their members in order and a chip for each (serving now, available, or why not), made,
// edited, reordered and removed through the host's configuration store, with its refusal shown in its own words.
import 'package:canoa_client/l10n/roles_text.dart';
import 'package:canoa_client/roles/role_models.dart' show RoleInfo, RunLimit;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/dialog_checks.dart';
import 'fixtures/fake_roles.dart';
import 'fixtures/roles_page.dart';
import 'fixtures/removal.dart';

Future<void> _pickDropdown(WidgetTester tester, Key dropdown, String label) async {
  await tester.ensureVisible(find.byKey(dropdown));
  await tester.tap(find.byKey(dropdown));
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 300));
  await tester.tap(find.text(label).last);
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 300));
}

/// Opens the dialog of the role [name] and lets it settle.
Future<void> _edit(WidgetTester tester, String name) async {
  await tester.ensureVisible(find.byKey(Key('role-edit $name')));
  await tester.tap(find.byKey(Key('role-edit $name')));
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 300));
}

Future<void> _type(WidgetTester tester, String key, String value) async {
  await tester.ensureVisible(find.byKey(Key(key)));
  await tester.enterText(find.byKey(Key(key)), value);
  await tester.pump();
}

String _typed(WidgetTester tester, String key) => tester.widget<TextField>(find.byKey(Key(key))).controller!.text;

/// Presses Save and lets the host be asked and the list read again.
Future<void> _save(WidgetTester tester) async {
  await tester.ensureVisible(find.byKey(const Key('role-save')));
  await tester.tap(find.byKey(const Key('role-save')));
  await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 300));
}

FakeRolesHost _withLimits(Map<String, int> limits, {List<String> strategy = const ['priority']}) => FakeRolesHost(
  roles: [roleOf('planner', [memberJson('Claude', serving: true)], runLimits: limits, strategy: strategy)],
);

void main() {
  testWidgets('a card per role shows its members in order, with a chip for what each can do now', (tester) async {
    await showRoles(tester);
    expect(find.byKey(const Key('role planner')), findsOneWidget);
    expect(find.text('Planner'), findsWidgets);
    expect(find.textContaining('First with usage'), findsNWidgets(2), reason: 'the planner and the reviewer both start with it');
    expect(find.textContaining('models report chat'), findsOneWidget);
    expect(find.textContaining('asks before moving to another agent'), findsOneWidget);
    expect(find.descendant(of: find.byKey(const Key('role-member planner 0')), matching: find.text('Claude · work · opus · high')), findsOneWidget);
    expect(find.descendant(of: find.byKey(const Key('role-member planner 1')), matching: find.text('Codex · gpt-5')), findsOneWidget);
    expect(find.descendant(of: find.byKey(const Key('role-chip planner 1')), matching: find.text('Serving now')), findsOneWidget);
    // A member out of usage says so in the host's words and when it may serve again; one that cannot run says why, and no time.
    final out = tester.widget<Text>(find.descendant(of: find.byKey(const Key('role-chip planner 0')), matching: find.byType(Text)));
    expect(out.data, startsWith('five-hour window used up · until '));
    expect(find.descendant(of: find.byKey(const Key('role-chip planner 2')), matching: find.text('not installed')), findsOneWidget);
  });

  testWidgets('a host that lists no role says so and offers Add a role', (tester) async {
    await showRoles(tester, host: FakeRolesHost());
    expect(find.byKey(const Key('roles-none')), findsOneWidget);
    expect(find.byKey(const Key('add-role')), findsOneWidget);
  });

  testWidgets('a host that cannot list roles says why instead of a card', (tester) async {
    await showRoles(tester, host: FakeRolesHost()..listFails = 'grant for accounts needed');
    expect(find.text('Roles are not available'), findsOneWidget);
    expect(find.text('Bad state: grant for accounts needed'), findsOneWidget);
    expect(find.byKey(const Key('add-role')), findsNothing);
  });

  testWidgets('adding a role writes [host.roles.NAME] through the host with the members in order and the handover choice', (tester) async {
    final (_, host) = await showRoles(tester, host: FakeRolesHost());
    await tester.tap(find.byKey(const Key('add-role')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    await tester.enterText(find.byKey(const Key('role-name')), 'executor');
    await tester.enterText(find.byKey(const Key('role-title')), 'Executor');
    await tester.ensureVisible(find.byKey(const Key('role-add-member')));
    await tester.tap(find.byKey(const Key('role-add-member')));
    await tester.pump();
    await tester.tap(find.byKey(const Key('role-add-member')));
    await tester.pump();
    await tester.enterText(find.byKey(const Key('role-member-model 0')), 'sonnet');
    await _pickDropdown(tester, const Key('role-member-agent 1 Claude'), 'Codex');
    await tester.enterText(find.byKey(const Key('role-member-model 1')), 'gpt-5');
    await _pickDropdown(tester, const Key('role-handover'), 'Ask me first');
    await _pickDropdown(tester, const Key('role-strategy'), 'Most usage left');
    await tester.ensureVisible(find.byKey(const Key('role-save')));
    await tester.tap(find.byKey(const Key('role-save')));
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    final (name, table) = host.written.single;
    expect(name, 'executor');
    expect(table['title'], 'Executor');
    expect(table['strategy'], 'headroom');
    expect(table['handover'], 'ask');
    expect(table['stick'], true);
    expect(table.containsKey('retry_task'), isFalse, reason: 'the host\'s default is not written');
    expect(table['members'], [
      {'agent': 'Claude', 'model': 'sonnet'},
      {'agent': 'Codex', 'model': 'gpt-5'},
    ]);
    expect(find.byKey(const Key('role-dialog')), findsNothing);
    expect(find.byKey(const Key('role executor')), findsOneWidget, reason: 'the list is read again after the write');
  });

  testWidgets('a new role goes on with its next member unless the switch is turned off, and only off is written', (tester) async {
    final (_, host) = await showRoles(tester, host: FakeRolesHost());
    await tester.tap(find.byKey(const Key('add-role')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    await tester.enterText(find.byKey(const Key('role-name')), 'executor');
    await tester.tap(find.byKey(const Key('role-add-member')));
    await tester.pump();
    await tester.ensureVisible(find.byKey(const Key('role-retry')));
    expect(tester.widget<SwitchListTile>(find.byKey(const Key('role-retry'))).value, isTrue);
    await tester.tap(find.byKey(const Key('role-retry')));
    await tester.pump();
    await tester.ensureVisible(find.byKey(const Key('role-save')));
    await tester.tap(find.byKey(const Key('role-save')));
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    expect(host.written.single.$2['retry_task'], false);
  });

  testWidgets('a name the host would refuse is not sent, and the host\'s own refusal is shown as it wrote it', (tester) async {
    final (_, host) = await showRoles(tester, host: FakeRolesHost());
    await tester.tap(find.byKey(const Key('add-role')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    await tester.enterText(find.byKey(const Key('role-name')), 'Big Name');
    await tester.tap(find.byKey(const Key('role-save')));
    await tester.pump();
    expect(find.byKey(const Key('role-problem')), findsOneWidget);
    expect(host.written, isEmpty);
    await tester.enterText(find.byKey(const Key('role-name')), 'planner');
    host.writeRefusal = 'host.roles.planner.members[0].agent: no agent called Nope';
    await tester.tap(find.byKey(const Key('role-save')));
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
    await tester.pump();
    expect(find.text('host.roles.planner.members[0].agent: no agent called Nope'), findsOneWidget);
    expect(find.byKey(const Key('role-dialog')), findsOneWidget, reason: 'the dialog stays to be put right');
  });

  testWidgets('editing reorders the members and keeps what the dialog does not show', (tester) async {
    final (_, host) = await showRoles(tester);
    await tester.tap(find.byKey(const Key('role-edit planner')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    expect(tester.widget<TextField>(find.byKey(const Key('role-name'))).enabled, isFalse, reason: 'a role keeps its name');
    await tester.ensureVisible(find.byKey(const Key('role-member-up 1')));
    await tester.tap(find.byKey(const Key('role-member-up 1')));
    await tester.pump();
    await tester.ensureVisible(find.byKey(const Key('role-save')));
    await tester.tap(find.byKey(const Key('role-save')));
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    final (_, table) = host.written.single;
    expect((table['members'] as List).map((each) => (each as Map)['agent']), ['Codex', 'Claude', 'Pi']);
    expect(table['handover'], 'ask');
    expect(table['needs'], ['chat']);
    expect((table['members'] as List).first, {'agent': 'Codex', 'model': 'gpt-5'});
  });

  testWidgets('saving a role keeps the limits of its runs, which the dialog does not show', (tester) async {
    final (_, host) = await showRoles(
      tester,
      host: FakeRolesHost(
        roles: [
          roleOf('planner', [memberJson('Claude', serving: true)], runLimits: {'max_asks': 0, 'attach_bytes': 4096}),
        ],
      ),
    );
    await tester.tap(find.byKey(const Key('role-edit planner')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    await tester.enterText(find.byKey(const Key('role-title')), 'Planner two');
    await tester.ensureVisible(find.byKey(const Key('role-save')));
    await tester.tap(find.byKey(const Key('role-save')));
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    final (_, table) = host.written.single;
    expect(table['title'], 'Planner two');
    expect(table['max_asks'], 0);
    expect(table['attach_bytes'], 4096);
    expect(table.containsKey('max_depth'), isFalse, reason: 'a default is not written');
  });

  testWidgets('each limit of a role\'s runs is a field of its own, empty for the host\'s default, and what is typed is written as a number', (tester) async {
    final (_, host) = await showRoles(tester);
    await _edit(tester, 'planner');
    expect(find.text('Runs of this role'), findsOneWidget);
    for (final key in ['max_asks', 'ask_minutes', 'attach_bytes', 'max_depth']) {
      expect(_typed(tester, 'role-limit $key'), isEmpty, reason: '$key is the host\'s default');
    }
    // The default is the hint, read from what the host said.
    expect(tester.widget<TextField>(find.byKey(const Key('role-limit max_asks'))).decoration!.hintText, '3');
    expect(tester.widget<TextField>(find.byKey(const Key('role-limit ask_minutes'))).decoration!.hintText, '30');
    expect(tester.widget<TextField>(find.byKey(const Key('role-limit attach_bytes'))).decoration!.hintText, '1');
    expect(tester.widget<TextField>(find.byKey(const Key('role-limit max_depth'))).decoration!.hintText, '2');
    await _type(tester, 'role-limit max_asks', '5');
    await _type(tester, 'role-limit ask_minutes', '45');
    await _type(tester, 'role-limit attach_bytes', '2');
    await _type(tester, 'role-limit max_depth', '4');
    await _save(tester);
    final (_, table) = host.written.single;
    expect(table['max_asks'], 5);
    expect(table['ask_minutes'], 45);
    expect(table['attach_bytes'], 2 * 1024 * 1024, reason: 'the size is typed in MB, the file holds bytes');
    expect(table['max_depth'], 4);
  });

  testWidgets('a limit that is emptied writes no key, and the rest are kept', (tester) async {
    final (_, host) = await showRoles(tester, host: _withLimits({'max_asks': 5, 'ask_minutes': 45, 'attach_bytes': 2 * 1024 * 1024, 'max_depth': 4}));
    await _edit(tester, 'planner');
    expect(_typed(tester, 'role-limit max_asks'), '5');
    expect(_typed(tester, 'role-limit attach_bytes'), '2');
    await _type(tester, 'role-limit ask_minutes', '');
    await _save(tester);
    final (_, table) = host.written.single;
    expect(table.containsKey('ask_minutes'), isFalse, reason: 'empty is the default, which is no key');
    expect(table['max_asks'], 5);
    expect(table['attach_bytes'], 2 * 1024 * 1024);
    expect(table['max_depth'], 4);
  });

  testWidgets('opening a role and saving it changes no limit and no strategy the person did not change', (tester) async {
    final limits = {'max_asks': 0, 'ask_minutes': 45, 'attach_bytes': 4096, 'max_depth': 4};
    final (_, host) = await showRoles(tester, host: _withLimits(limits, strategy: ['priority', 'headroom']));
    await _edit(tester, 'planner');
    await _save(tester);
    final (_, table) = host.written.single;
    for (final MapEntry(:key, :value) in limits.entries) {
      expect(table[key], value, reason: key);
    }
    expect(table['strategy'], ['priority', 'headroom'], reason: 'two names stay a list');
  });

  testWidgets('zero questions is a value the field shows and writes, not an empty field', (tester) async {
    final (_, host) = await showRoles(tester, host: _withLimits({'max_asks': 0}));
    await _edit(tester, 'planner');
    expect(_typed(tester, 'role-limit max_asks'), '0');
    await _save(tester);
    expect(host.written.single.$2['max_asks'], 0);
    await _edit(tester, 'planner');
    await _type(tester, 'role-limit max_asks', '');
    await _type(tester, 'role-limit max_asks', '0');
    await _save(tester);
    expect(host.written.last.$2['max_asks'], 0);
  });

  testWidgets('a size that is no round number is shown in bytes and written as it was, and a round one in the largest unit', (tester) async {
    final (_, host) = await showRoles(tester, host: _withLimits({'attach_bytes': 1500}));
    await _edit(tester, 'planner');
    expect(_typed(tester, 'role-limit attach_bytes'), '1500');
    expect(find.text('bytes'), findsOneWidget);
    await _save(tester);
    expect(host.written.single.$2['attach_bytes'], 1500, reason: 'nothing was rounded');
    // 3 KB is whole in KB, 3 MB in MB.
    await _edit(tester, 'planner');
    await _type(tester, 'role-limit attach_bytes', '3');
    await tester.ensureVisible(find.byKey(const Key('role-limit-unit')));
    await tester.tap(find.byKey(const Key('role-limit-unit')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    await tester.tap(find.text('KB').last);
    await tester.pump();
    await _save(tester);
    expect(host.written.last.$2['attach_bytes'], 3 * 1024);
    expect(host.roles.single.runLimits['attach_bytes'], 3 * 1024, reason: 'the list says what the host holds now');
    await _edit(tester, 'planner');
    expect(_typed(tester, 'role-limit attach_bytes'), '3');
    expect(find.text('KB'), findsWidgets);
  });

  testWidgets('a limit outside the host\'s bounds is not sent and says which bound, and the host\'s own refusal is shown as it wrote it', (tester) async {
    final (_, host) = await showRoles(tester);
    await _edit(tester, 'planner');
    await _type(tester, 'role-limit ask_minutes', '0');
    await _save(tester);
    expect(find.text('Minutes a question waits must be at least 1'), findsOneWidget);
    expect(host.written, isEmpty);
    await _type(tester, 'role-limit ask_minutes', '5');
    await _type(tester, 'role-limit attach_bytes', '5');
    await _save(tester);
    expect(find.text('Largest attachment must be at most 4 MB'), findsOneWidget);
    expect(host.written, isEmpty);
    await _type(tester, 'role-limit attach_bytes', '2');
    host.writeRefusal = 'host.roles.planner: max_depth is at least 1';
    await _save(tester);
    expect(find.text('host.roles.planner: max_depth is at least 1'), findsOneWidget);
    expect(find.byKey(const Key('role-dialog')), findsOneWidget, reason: 'the dialog stays to be put right');
    expect(_typed(tester, 'role-limit ask_minutes'), '5', reason: 'what was typed is still there');
  });

  testWidgets('the bounds are the host\'s: a host that allows 10 deep and no questions past 9 is read, not a list of the app\'s', (tester) async {
    final host = _withLimits({})..limits = const {'max_asks': RunLimit(byDefault: 9, most: 9), 'max_depth': RunLimit(byDefault: 7, least: 2, most: 10)};
    await showRoles(tester, host: host);
    await _edit(tester, 'planner');
    expect(tester.widget<TextField>(find.byKey(const Key('role-limit max_asks'))).decoration!.hintText, '9');
    expect(tester.widget<TextField>(find.byKey(const Key('role-limit max_depth'))).decoration!.hintText, '7');
    expect(find.byKey(const Key('role-limit ask_minutes')), findsNothing, reason: 'a limit the host did not describe has no field');
    await _type(tester, 'role-limit max_depth', '11');
    await _save(tester);
    expect(find.text('How deep runs may go must be 2 to 10'), findsOneWidget);
  });

  testWidgets('a card shows the strategies in order, and the dialog starts from them', (tester) async {
    await showRoles(tester);
    expect(find.textContaining('First with usage, then Most usage left'), findsOneWidget, reason: 'the reviewer\'s list');
    await _edit(tester, 'reviewer');
    expect(find.byKey(const Key('role-strategy-row 1')), findsOneWidget);
    expect(find.byKey(const Key('role-strategy-row 2')), findsNothing);
    expect(find.descendant(of: find.byKey(const Key('role-strategy-row 1')), matching: find.text('1. Most usage left')), findsOneWidget);
  });

  testWidgets('strategies that settle ties are added, reordered and removed, and only what the host accepts is offered', (tester) async {
    final (_, host) = await showRoles(tester);
    await _edit(tester, 'reviewer');
    // The first may not be one that already settles ties, nor "In turn" while others come after it.
    await tester.ensureVisible(find.byKey(const Key('role-strategy')));
    await tester.tap(find.byKey(const Key('role-strategy')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    expect(find.text('In turn'), findsNothing);
    expect(find.text('Longest unused'), findsOneWidget);
    await tester.tapAt(const Offset(1, 1));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    // What may be added leaves out what is already there.
    Future<void> add(String name) async {
      await tester.ensureVisible(find.byKey(const Key('role-strategy-add')));
      await tester.tap(find.byKey(const Key('role-strategy-add')));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
      await tester.tap(find.byKey(Key('role-strategy-add $name')));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
    }

    await tester.ensureVisible(find.byKey(const Key('role-strategy-add')));
    await tester.tap(find.byKey(const Key('role-strategy-add')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    expect(find.byKey(const Key('role-strategy-add priority')), findsNothing);
    expect(find.byKey(const Key('role-strategy-add headroom')), findsNothing);
    expect(find.byKey(const Key('role-strategy-add least_recent')), findsOneWidget);
    expect(find.byKey(const Key('role-strategy-add round_robin')), findsOneWidget);
    await tester.tap(find.byKey(const Key('role-strategy-add least_recent')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    // First with usage, Most usage left, Longest unused: the last one moves up.
    await tester.ensureVisible(find.byKey(const Key('role-strategy-up 2')));
    await tester.tap(find.byKey(const Key('role-strategy-up 2')));
    await tester.pump();
    expect(find.descendant(of: find.byKey(const Key('role-strategy-row 1')), matching: find.text('1. Longest unused')), findsOneWidget);
    expect(tester.widget<IconButton>(find.byKey(const Key('role-strategy-up 1'))).onPressed, isNull, reason: 'the first is chosen above, not moved into');
    await add('round_robin');
    expect(tester.widget<PopupMenuButton<String>>(find.byKey(const Key('role-strategy-add'))).enabled, isFalse, reason: 'nothing comes after "In turn"');
    expect(tester.widget<IconButton>(find.byKey(const Key('role-strategy-down 2'))).onPressed, isNull, reason: 'it may not pass "In turn"');
    expect(tester.widget<IconButton>(find.byKey(const Key('role-strategy-up 3'))).onPressed, isNull, reason: '"In turn" stays last');
    await _save(tester);
    expect(host.written.single.$2['strategy'], ['priority', 'least_recent', 'headroom', 'round_robin']);
    // Taking them out until one is left writes it as plain text.
    await _edit(tester, 'reviewer');
    for (var i = 0; i < 3; i++) {
      await tester.ensureVisible(find.byKey(const Key('role-strategy-remove 1')));
      await tester.tap(find.byKey(const Key('role-strategy-remove 1')));
      await tester.pump();
    }
    expect(find.byKey(const Key('role-strategy-row 1')), findsNothing);
    await _save(tester);
    expect(host.written.last.$2['strategy'], 'priority');
  });

  testWidgets('"In turn" can be the one strategy, and the first can be changed while others settle ties', (tester) async {
    final (_, host) = await showRoles(tester);
    await _edit(tester, 'planner');
    await _pickDropdown(tester, const Key('role-strategy'), 'In turn');
    expect(tester.widget<PopupMenuButton<String>>(find.byKey(const Key('role-strategy-add'))).enabled, isFalse, reason: 'nothing comes after "In turn"');
    await _pickDropdown(tester, const Key('role-strategy'), 'Longest unused');
    await tester.ensureVisible(find.byKey(const Key('role-strategy-add')));
    await tester.tap(find.byKey(const Key('role-strategy-add')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    await tester.tap(find.byKey(const Key('role-strategy-add headroom')));
    await tester.pump();
    await _save(tester);
    expect(host.written.single.$2['strategy'], ['least_recent', 'headroom']);
  });

  testWidgets('the fields have names a screen reader reads, and a unit that is named', (tester) async {
    final handle = tester.ensureSemantics();
    await showRoles(tester);
    await _edit(tester, 'planner');
    for (final (key, label) in [
      ('role-limit max_asks', 'Questions it may ask'),
      ('role-limit ask_minutes', 'Minutes a question waits'),
      ('role-limit attach_bytes', 'Largest attachment'),
      ('role-limit max_depth', 'How deep runs may go'),
    ]) {
      await tester.ensureVisible(find.byKey(Key(key)));
      await tester.pump();
      expect(find.bySemanticsLabel(RegExp(label)), findsWidgets, reason: key);
    }
    expect(find.bySemanticsLabel(RegExp('Unit')), findsWidgets);
    expect(find.byTooltip('Add a strategy for ties'), findsOneWidget);
    handle.dispose();
  });

  testWidgets('the dialog fits a phone 360 wide, with the new fields and the strategies', (tester) async {
    await showRoles(tester, size: const Size(360, 800));
    await _edit(tester, 'reviewer');
    for (final key in ['role-strategy-row 1', 'role-strategy-add', 'role-limit max_asks', 'role-limit attach_bytes', 'role-limit-unit', 'role-limit max_depth']) {
      await tester.ensureVisible(find.byKey(Key(key)));
      await tester.pump();
      expect(tester.takeException(), isNull, reason: key);
      final box = tester.getRect(find.byKey(Key(key)));
      expect(box.left >= 0 && box.right <= 360, isTrue, reason: '$key stays in the window: $box');
    }
  });

  testWidgets('removing a role asks first, then takes its table out', (tester) async {
    final (_, host) = await showRoles(tester);
    await tester.tap(find.byKey(const Key('role-remove planner')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    expect(removalDialog, findsOneWidget);
    expect(host.removed, isEmpty);
    await agreeToRemove(tester);
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    expect(host.removed, ['planner']);
    expect(find.byKey(const Key('role planner')), findsNothing);
  });

  testWidgets('the page reads in Spanish when the language is Spanish', (tester) async {
    await showRoles(tester, language: 'es');
    expect(find.text('Añadir un rol'), findsOneWidget);
    expect(find.text('Atiende ahora'), findsNWidgets(2), reason: 'a chip for the planner and one for the reviewer');
    expect(find.textContaining('pregunta antes de pasar a otro agente'), findsOneWidget);
    expect(find.text('Add a role'), findsNothing);
  });

  testWidgets('the new fields and strategies read in Spanish', (tester) async {
    await showRoles(tester, language: 'es');
    expect(find.textContaining('El primero con uso disponible, luego El que más uso tenga disponible'), findsOneWidget);
    await _edit(tester, 'reviewer');
    await tester.ensureVisible(find.byKey(const Key('role-limit max_asks')));
    await tester.pump();
    expect(find.text('Ejecuciones de este rol'), findsOneWidget);
    expect(find.text('Preguntas que puede hacer'), findsOneWidget);
    expect(find.text('Añadir una estrategia para desempatar'), findsOneWidget);
    expect(find.text('Runs of this role'), findsNothing);
  });

  test('saving a role keeps the word its runs end with', () {
    final role = RoleInfo.parse({'name': 'r', 'ends_with': 'DONE', 'members': const <Object>[]})!;
    expect(role.copyWith(title: 'Renamed').toTable()['ends_with'], 'DONE');
  });

  test('English and Spanish have every key of roles, and Spanish has no more', () {
    expect(rolesSpanish.keys.toSet(), rolesEnglish.keys.toSet());
    const alike = {'roles.unit.b', 'roles.unit.kb', 'roles.unit.mb'};
    for (final key in rolesEnglish.keys.where((each) => RegExp(r'^roles\.(limit|strategy_|runs|unit|max_asks)').hasMatch(each) && !alike.contains(each))) {
      expect(rolesSpanish[key], isNot(rolesEnglish[key]), reason: '$key is translated');
    }
  });

  for (final width in [390.0, 1200.0]) {
    testWidgets('the role dialog at $width wide with text at 200% fits and asks before what is written is thrown away', (tester) async {
      await showRoles(tester, host: FakeRolesHost());
      await checkFormDialog(
        tester,
        width: width,
        open: () => revealAndTap(tester, find.byKey(const Key('add-role'))),
        dialog: find.byKey(const Key('role-dialog')),
        action: find.byKey(const Key('role-save')),
        write: () => tester.enterText(find.byKey(const Key('role-name')), 'executor'),
      );
    });
  }
}
