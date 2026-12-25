// What a page that listens to less than the whole store still follows: a conversation's title in its header and in the rail, a
// request that arrives (in front and behind), the usage of a conversation and of an account, and the family a theme follows.
// The home and its pages do not rebuild at each notice of the store, so each of these has its own way to the screen.
import 'package:canoa/accounts/accounts_controller.dart';
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/ledger/session_ledger.dart';
import 'package:canoa/session_store.dart';
import 'package:flutter/foundation.dart' show ValueNotifier;
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart' show ListTile;

import 'fixtures/app_fixture.dart';
import 'fixtures/fake_accounts.dart';
import 'fixtures/options_agent.dart';
import 'fixtures/scripted_agent.dart';

int get _now => DateTime.now().millisecondsSinceEpoch ~/ 1000;

/// The rail's row of [title]: a list tile that says it.
Finder _row(String title) => find.ancestor(of: find.text(title), matching: find.byType(ListTile));

void main() {
  testWidgets('a conversation named by the person is named in its header and in the rail', (tester) async {
    final store = SessionStore();
    await pumpApp(tester, store, size: const Size(1500, 900));
    final agent = ScriptedAgent();
    final session = await tester.runAsync(() => agent.start(store)) as ChatSession;
    await settle(tester);
    expect(find.text('Fix calc'), findsWidgets);

    store.rename(session, 'Renamed by ana');
    await tester.pump();
    expect(find.text('Renamed by ana'), findsNWidgets(2), reason: 'the header and the rail');
    expect(find.text('Fix calc'), findsNothing);
  });

  testWidgets('a request arrives in the conversation in front and in one behind it, which the rail says before it is opened', (tester) async {
    final store = SessionStore();
    await pumpApp(tester, store, size: const Size(1500, 900));
    final behind = ScriptedAgent(), front = ScriptedAgent();
    final first = await tester.runAsync(() => behind.start(store)) as ChatSession;
    store.rename(first, 'Behind');
    final second = await tester.runAsync(() => front.start(store)) as ChatSession;
    store.rename(second, 'In front');
    await settle(tester);
    expect(store.selectedId, second.id);
    expect(find.byKey(const Key('permission-deny')), findsNothing);

    behind.ask(11, 'Edit a.txt');
    await settle(tester);
    expect(first.needsYou, isTrue);
    expect(find.descendant(of: _row('Behind'), matching: find.text('Needs you')), findsOneWidget, reason: 'the row of the session behind');
    expect(find.byKey(const Key('permission-deny')), findsNothing, reason: 'nothing is asked of the conversation in front');

    front.ask(12, 'Edit b.txt');
    await settle(tester);
    expect(find.byKey(const Key('permission-deny')), findsOneWidget, reason: 'the conversation in front shows its request');
    expect(find.descendant(of: _row('In front'), matching: find.text('Needs you')), findsOneWidget);

    store.select(first.id);
    await settle(tester);
    expect(find.byKey(const Key('permission-deny')), findsOneWidget, reason: 'the one behind shows its own once opened');
    await tester.tap(find.byKey(const Key('permission-deny')));
    await settle(tester);
    expect(find.byKey(const Key('permission-deny')), findsNothing);
    expect(find.descendant(of: _row('Behind'), matching: find.text('Needs you')), findsNothing);
  });

  testWidgets('what a conversation spent is told under its transcript as it arrives', (tester) async {
    final store = SessionStore();
    await pumpApp(tester, store, size: const Size(1500, 900));
    final agent = ScriptedAgent();
    await tester.runAsync(() => agent.start(store));
    await settle(tester);
    agent.update({'sessionUpdate': 'usage_update', 'used': 500, 'size': 1000, 'cost': {'amount': 0.25, 'currency': 'USD'}});
    await settle(tester);
    expect(find.textContaining('0.25'), findsWidgets);
    agent.update({'sessionUpdate': 'usage_update', 'used': 600, 'size': 1000, 'cost': {'amount': 0.75, 'currency': 'USD'}});
    await settle(tester);
    expect(find.textContaining('0.75'), findsWidgets);
  });

  testWidgets('a report of an account\'s allowances reaches the list of accounts', (tester) async {
    final agent = OptionsAgent()
      ..usage = {
        'supported': true,
        'sources': ['reported'],
        'account': 'id-work',
        'revision': 1,
        'observed_at': _now,
        'buckets': [
          {'id': 'session', 'models': {'kind': 'all'}, 'unit': 'permille', 'used': 100, 'limit': 1000, 'refill': {'kind': 'unknown'}, 'status': 'ok', 'observed_at': _now, 'source': 'reported'},
        ],
      };
    final store = SessionStore(ledger: SessionLedger(MemoryLedgerBackend()));
    await pumpApp(tester, store, linked: agent.openLink, config: const CanoaConfig(agents: [scripted]));
    await newSession(tester);
    await chooseSource(tester, 'Scripted');
    await openFolder(tester);
    await send(tester, 'Say hello');
    await settle(tester, 150);
    expect(store.accountUsage['id-work'], isNotNull, reason: 'the session heard the report');
    expect(store.usageHeard.value, greaterThan(0), reason: 'and said so to what lists the accounts');

    final heard = ValueNotifier<int>(0);
    final accounts = AccountsController(
      host: FakeAccountsHost(accounts: [account('work')]),
      config: () => const CanoaConfig(),
      change: (_) async {},
      usage: (id) => store.accountUsage[id],
      usageHeard: heard,
    );
    var told = 0;
    accounts.addListener(() => told++);
    heard.value++;
    expect(told, 1, reason: 'the list is drawn again for a report');
    accounts.dispose();
    heard.value++;
    expect(told, 1, reason: 'and not once it is gone');
    await finish(tester);
  });

  testWidgets('a notice of one conversation\'s own content does not reach a view of another, and any other notice reaches both', (tester) async {
    final store = SessionStore();
    final one = store.addProviderSession(title: 'One', agent: 'Scripted', peerId: 'local:a', remoteSessionId: 'r1');
    final two = store.addProviderSession(title: 'Two', agent: 'Scripted', peerId: 'local:b', remoteSessionId: 'r2');
    final reached = <(bool, bool)>[];
    store.addListener(() => reached.add((store.noticeReaches(one), store.noticeReaches(two))));
    store.rename(two, 'Two, renamed');
    expect(reached.last, (true, true), reason: 'a rename is nobody\'s content alone');
    one.chat.note('A note in the first conversation');
    expect(reached.last, (true, false), reason: 'content of the first concerns the view of the first');
    expect(store.noticeReaches(two), isTrue, reason: 'outside a notice nothing is held back');
  });

  testWidgets('a language chosen in Settings words the page at once, and the home built above it follows', (tester) async {
    final store = SessionStore();
    final written = await pumpApp(tester, store, size: const Size(1500, 900));
    await tester.tap(find.byKey(const ValueKey('section settings')));
    await frames(tester);
    await tester.tap(find.byKey(const Key('settings-nav-appearance')));
    await frames(tester);
    expect(find.text('Language'), findsOneWidget);
    await tester.tap(find.byKey(const Key('settings-language')));
    await frames(tester);
    await tester.tap(find.text('Español').last);
    await frames(tester);
    expect(written.last.language, 'es');
    expect(find.text('Idioma'), findsOneWidget, reason: 'the page chosen in');
    expect(find.text('Language'), findsNothing);
  });
}
