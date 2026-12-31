// An account offered from a source the host serves is there with nothing started again. A source it does not serve yet needs the host
// to start again, which ends the sessions open on it: with some open, the person is asked first and told which end (and can leave the
// change for the next start); with none open, nothing is asked.
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/ledger/session_ledger.dart';
import 'package:canoa/session_store.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/app_fixture.dart';
import 'fixtures/fake_accounts.dart';
import 'fixtures/fake_host.dart';
import 'fixtures/options_agent.dart';

const _config = CanoaConfig(host: {
  'agents': {
    'Claude-accounts': {'harness': 'claude', 'accounts': ['work'], 'peers': <String>[]},
  },
});

SessionStore _store() => SessionStore(ledger: SessionLedger(MemoryLedgerBackend()));

/// Opens Settings at Accounts and offers `metered` from the entry.
Future<void> _offerMetered(WidgetTester tester) async {
  await tester.tap(find.byKey(const ValueKey('section settings')));
  await frames(tester);
  await tester.tap(find.byKey(const Key('settings-nav-accounts')));
  await frames(tester);
  await tester.tap(find.byKey(const Key('account-menu metered')));
  await frames(tester);
  await tester.tap(find.byKey(const Key('account-offer metered Claude-accounts')));
  await frames(tester);
}

void main() {
  late int starts;
  late OptionsAgent agent;
  late FakeAccountsHost accounts;

  setUp(() {
    starts = 0;
    agent = OptionsAgent();
    accounts = FakeAccountsHost(accounts: [account('work', kind: 'claude-login'), account('metered')]);
  });

  Future<List<CanoaConfig>> app(WidgetTester tester, SessionStore store, {Future<CanoaConfig> Function()? readConfig}) => pumpApp(
    tester,
    store,
    config: _config,
    readConfig: readConfig,
    accountsHost: accounts,
    host: linkedHost(agent.openLink, sources: () {
      starts++;
      return defaultLocalSources;
    }),
  );

  testWidgets('a source the host serves offers the account with nothing asked and nothing started again', (tester) async {
    final store = _store();
    await app(tester, store);
    await newSession(tester);
    await chooseSource(tester, 'Claude');
    await openFolder(tester);
    await send(tester, 'Say hello');
    await settle(tester, 150);
    final before = starts;
    await _offerMetered(tester);
    await settle(tester);
    expect(accounts.offers.last.$2, ['work', 'metered']);
    expect(find.byKey(const Key('restart-accounts')), findsNothing);
    expect(starts, before);
    await finish(tester);
  });

  testWidgets('with a session open, the person is asked, told which session ends, and can leave it for the next start', (tester) async {
    accounts.unserved = true;
    final store = _store();
    final written = await app(tester, store);
    await newSession(tester);
    await chooseSource(tester, 'Claude');
    await openFolder(tester);
    await send(tester, 'Say hello');
    await settle(tester, 150);
    final title = store.sessions.firstWhere((session) => !session.isDraft).title;
    final before = starts;

    await _offerMetered(tester);
    expect(find.byKey(const Key('restart-accounts')), findsOneWidget);
    expect(find.descendant(of: find.byKey(const Key('restart-accounts')), matching: find.textContaining(title)), findsWidgets);
    await tester.tap(find.byKey(const Key('restart-accounts-later')));
    await frames(tester);
    // Asked of the host, which writes canoa.cfg, and not applied: the host was not started again. The app wrote nothing itself.
    expect(accounts.offers.last.$1, 'Claude-accounts');
    expect(accounts.offers.last.$2, ['work', 'metered']);
    expect(written, isEmpty, reason: 'a write of the copy this app holds could undo what the host just wrote');
    expect(starts, before);
    await finish(tester);
  });

  testWidgets('an offer is written by the host alone: the app reads canoa.cfg again after it and writes none of it', (tester) async {
    // What the host wrote while this app held an older copy: the entry it made, which the app never saw.
    const written = CanoaConfig(host: {
      'agents': {
        'Claude-accounts': {'harness': 'claude', 'accounts': ['work', 'metered'], 'peers': <String>[]},
        'Claude': {'harness': 'claude', 'accounts': ['work']},
      },
    });
    var reads = 0;
    final saved = await app(tester, _store(), readConfig: () async {
      reads++;
      return reads > 1 ? written : _config;
    });
    await _offerMetered(tester);
    await settle(tester);
    expect(saved, isEmpty, reason: 'writing the copy this app holds over canoa.cfg would undo the entry the host made');
    expect(reads, greaterThan(1), reason: 'the file is read again once the host changed it');
    expect(accounts.offers, isNotEmpty);
    await finish(tester);
  });

  testWidgets('answering Restart now starts the host again', (tester) async {
    accounts.unserved = true;
    final store = _store();
    await app(tester, store);
    await newSession(tester);
    await chooseSource(tester, 'Claude');
    await openFolder(tester);
    await send(tester, 'Say hello');
    await settle(tester, 150);
    final before = starts;
    await _offerMetered(tester);
    await tester.tap(find.byKey(const Key('restart-accounts-now')));
    await settle(tester);
    expect(starts, greaterThan(before));
    await finish(tester);
  });

  testWidgets('with nothing open nothing is asked, and the host restarts', (tester) async {
    accounts.unserved = true;
    final written = await app(tester, _store());
    final before = starts;
    await _offerMetered(tester);
    expect(find.byKey(const Key('restart-accounts')), findsNothing);
    await settle(tester);
    expect(accounts.offers.last.$1, 'Claude-accounts');
    expect(accounts.offers.last.$2, ['work', 'metered']);
    expect(written, isEmpty);
    expect(starts, greaterThan(before));
    await finish(tester);
  });
}
