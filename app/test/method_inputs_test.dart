// What a sign-in method asks before it runs is the schema form every other form of the app is, inside the shared account dialog:
// members follow the schema's x-order, an x-advanced one is folded, a number is checked as JSON Schema reads it, and what is
// needed and not given keeps the sign-in from starting.
import 'package:canoa/accounts/account_screens.dart';
import 'package:canoa/accounts/accounts_controller.dart';
import 'package:canoa/config/canoa_config.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/fake_accounts.dart';
import 'fixtures/guatiao_fixture.dart';

const _schema = {
  'type': 'object',
  'required': ['email'],
  'properties': {
    'issuer': {'type': 'string', 'title': 'Issuer', 'x-advanced': true},
    'port': {'type': 'integer', 'title': 'Port', 'minimum': 1, 'x-order': 1},
    'email': {'type': 'string', 'title': 'Email', 'x-order': 0, 'examples': ['ana@example.org']},
    'region': {'type': 'string', 'title': 'Region', 'default': 'us'},
  },
};

/// The shared dialog at the second step of the one method the host's Claude has, which asks [_schema].
Future<FakeAccountsHost> _open(WidgetTester tester) async {
  await tester.binding.setSurfaceSize(const Size(800, 1600));
  addTearDown(() => tester.binding.setSurfaceSize(null));
  final host = FakeAccountsHost();
  host.catalogs['claude'] = {
    'kinds': [
      {'id': 'k', 'title': 'Key'},
    ],
    'logins': [
      {'id': 'form', 'title': 'With a form', 'produces': 'k', 'inputs': _schema},
    ],
  };
  final accounts = AccountsController(host: host, config: () => const CanoaConfig(), change: (_) async {});
  await tester.pumpWidget(MaterialApp(
    home: Builder(
      builder: (context) => TextButton(
        key: const Key('open'),
        onPressed: () => showCanoaAccountDialog(context, accounts, provider: 'claude_accounts'),
        child: const Text('open'),
      ),
    ),
  ));
  await tester.tap(find.byKey(const Key('open')));
  await tester.pumpAndSettle();
  await tester.tap(find.byKey(const Key('login-method form')));
  await tester.pump();
  await tester.tap(find.byKey(const Key('account-start')));
  await tester.pumpAndSettle();
  return host;
}

FilledButton _start(WidgetTester tester) => tester.widget<FilledButton>(find.byKey(const Key('account-start')));

void main() {
  testForm('it follows the schema: x-order sets the order, an advanced member is folded, and a default is what the box starts with', (tester) async {
    await _open(tester);
    double top(String key) => tester.getTopLeft(find.byKey(Key('form-field-$key'))).dy;
    expect(top('email'), lessThan(top('port')), reason: 'x-order 0 before 1');
    expect(top('port'), lessThan(top('region')), reason: 'an explicit order before the rest');
    expect(find.byKey(const Key('form-field-issuer')), findsNothing, reason: 'an advanced member is under Advanced');
    await tester.tap(find.text('Advanced'));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('form-field-issuer')), findsOneWidget);
    expect(tester.widget<TextField>(find.byKey(const Key('form-field-region'))).controller!.text, 'us');
  });

  testForm('a member needed and not given, and a number the schema refuses, keep it from starting and say why', (tester) async {
    final host = await _open(tester);
    expect(_start(tester).onPressed, isNull, reason: 'the email is needed');
    expect(find.byKey(const Key('form-problem-email')), findsNothing, reason: 'nothing is said before anything is typed');

    await tester.tap(find.byKey(const Key('form-field-email')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('ana@example.org').last);
    await tester.pumpAndSettle();
    expect(_start(tester).onPressed, isNotNull);

    await tester.enterText(find.byKey(const Key('form-field-port')), '2.5');
    await tester.pump();
    expect(tester.widget<Text>(find.byKey(const Key('form-problem-port'))).data, 'A whole number, please.');
    expect(_start(tester).onPressed, isNull);

    await tester.enterText(find.byKey(const Key('form-field-port')), '0');
    await tester.pump();
    expect(tester.widget<Text>(find.byKey(const Key('form-problem-port'))).data, 'At least 1.');

    await tester.enterText(find.byKey(const Key('form-field-port')), '587');
    await tester.pump();
    await tester.tap(find.byKey(const Key('account-start')));
    await tester.pump();
    expect(host.inputsGiven.single, {'email': 'ana@example.org', 'port': 587, 'region': 'us'});
    expect(host.signIns.single.method, 'form');
  });
}
