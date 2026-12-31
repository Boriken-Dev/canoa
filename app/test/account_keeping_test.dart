// Where an account's login is kept: the dialog of the account's menu writes the vault, the item, the uses and the copies whole, says
// who has the login now, and ends a hold.
import 'package:canoa/accounts/account_models.dart';
import 'package:canoa/accounts/accounts_controller.dart';
import 'package:canoa/accounts/accounts_section.dart';
import 'package:canoa/config/canoa_config.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/fake_accounts.dart';

AccountInfo _work({String kind = 'claude-login'}) => AccountInfo.parse({
  'name': 'work',
  'provider': 'claude_accounts',
  'agent': 'claude',
  'kind': kind,
  'id': 'id-work',
  'state': 'in use',
  'vault': 'team',
  'uses_at_once': 1,
  'holders': [
    {'id': 'h1', 'name': 'Canoa on ana-laptop', 'renews': false, 'ends_in': 60},
  ],
})!;

Future<FakeAccountsHost> _open(WidgetTester tester) async {
  tester.view.physicalSize = const Size(900, 1400);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  final host = FakeAccountsHost(accounts: [_work()])..hostVaults = const ['file', 'team'];
  final controller = AccountsController(host: host, config: () => const CanoaConfig(), change: (edit) async {});
  await tester.pumpWidget(MaterialApp(home: Scaffold(body: SingleChildScrollView(child: AccountsSection(controller: controller)))));
  await tester.pumpAndSettle();
  await tester.tap(find.byKey(const Key('account-menu work')));
  await tester.pumpAndSettle();
  await tester.tap(find.byKey(const Key('account-keep work')));
  await tester.pumpAndSettle();
  return host;
}

void main() {
  test('a row says where its login is kept and who has it', () {
    final work = _work();
    expect((work.vault, work.item, work.usesAtOnce, work.sessionCopies), ('team', null, 1, false));
    expect(work.holders.single.name, 'Canoa on ana-laptop');
  });

  testWidgets('what is chosen is written whole', (tester) async {
    final host = await _open(tester);
    await tester.enterText(find.byKey(const Key('account-keep-item')), 'claude-team');
    await tester.enterText(find.byKey(const Key('account-keep-uses')), '');
    await tester.tap(find.byKey(const Key('account-keep-copies')));
    await tester.pump();
    await tester.tap(find.byKey(const Key('account-keep-save')));
    await tester.pumpAndSettle();
    expect(host.kept, [('work', vault: 'team', item: 'claude-team', usesAtOnce: null, sessionCopies: true)]);
    expect(find.byKey(const Key('account-keep-dialog')), findsNothing);
  });

  testWidgets('a refusal is shown in the host\'s words and nothing closes', (tester) async {
    final host = await _open(tester);
    host.keepRefusal = 'no entry team of [secrets.providers] keeps logins';
    await tester.tap(find.byKey(const Key('account-keep-save')));
    await tester.pumpAndSettle();
    expect(find.textContaining('keeps logins'), findsOneWidget);
  });

  testWidgets('somebody\'s hold is ended from the account', (tester) async {
    final host = await _open(tester);
    expect(find.text('Canoa on ana-laptop uses it'), findsOneWidget);
    await tester.tap(find.byKey(const Key('account-free h1')));
    await tester.pumpAndSettle();
    expect(host.freed, [('work', 'h1')]);
    expect(find.byKey(const Key('account-holder h1')), findsNothing);
  });
}
