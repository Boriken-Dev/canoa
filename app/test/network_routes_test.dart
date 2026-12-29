// Settings' Network page over a scripted host: the routes with the default badged and where each is used, a route made from the schema
// of its provider as one `routes/set` call, the default changed, a route tried and removed after asking, and the host's refusal shown
// in its own words.
@Timeout(Duration(minutes: 3))
library;

import 'dart:io';

import 'package:canoa/accounts/accounts_controller.dart';
import 'package:canoa/accounts/accounts_section.dart';
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/desktop/control_client.dart' show ControlFailed;
import 'package:canoa/l10n/app_text.dart' show AppTextHost;
import 'package:canoa/profile/profile_items.dart';
import 'package:canoa/profile/report.dart' show linkMeta;
import 'package:canoa/settings/network_routes.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/fake_accounts.dart';
import 'fixtures/settings_fixture.dart';
import 'fixtures/store_fixtures.dart' show PlatformTolerant;
import 'fixtures/guatiao_fixture.dart';

/// A host with the two routes every host has, one the person made, and the manual provider to make more.
final class ScriptedRoutes {
  ScriptedRoutes({this.refuse});

  String? refuse;
  final calls = <(String, Map<String, Object?>)>[];
  String defaultRoute = 'system';

  /// The default the host started with: it does not move while it runs.
  final inForce = 'system';
  final shared = <String, List<String>>{};
  final accountRoutes = <String, String>{};
  final made = <String, Map<String, Object?>>{
    'corp': {'https_proxy': 'proxy.corp:8080'},
  };

  /// The routes that ask to be unlocked, and the ones this connection has unlocked.
  final asking = <String>{};
  final unlocked = <String>{};
  final leftOut = <Map<String, Object?>>[];

  static final _manual = {
    'type': 'object',
    'properties': {
      'all_proxy': {'type': 'string', 'title': 'Any other proxy'},
      'password_env': {'type': 'string', 'title': 'Password variable'},
    },
  };

  Future<Object?> call(String method, Map<String, Object?> params) async {
    calls.add((method, params));
    switch (method) {
      case 'routes/list':
        return {
          'default': defaultRoute,
          'link': 7,
          'left_out': leftOut,
          'routes': [
            for (final name in ['system', 'direct', ...made.keys])
              {
                'name': name,
                'provider': made.containsKey(name) ? 'manual' : name,
                'title': made.containsKey(name) ? 'Manual proxy' : (name == 'system' ? 'System' : 'Direct'),
                'default': name == defaultRoute,
                'in_force': name == inForce,
                'builtin': !made.containsKey(name),
                'settings': made[name],
                'share_with': shared[name] ?? [],
                'uses': {'host': name == defaultRoute, 'accounts': name == 'corp' ? ['work'] : [], 'profiles': []},
                'leases': name == defaultRoute ? 1 : 0,
                'state': name == defaultRoute ? 'following the system' : null,
                'problems': name == 'corp' ? ['password_env names PW, a variable that is not set'] : [],
                if (asking.contains(name)) 'unlock': {'title': 'Passphrase of the office identity', 'unlocked': unlocked.contains(name)},
              },
          ],
        };
      case 'routes/offers':
        return {
          'offers': [
            {'provider': 'manual', 'origin': 'built-in', 'title': 'Manual proxy', 'description': 'The proxy you type.', 'sharing': 'Shared', 'secrets': ['password_env'], 'schema': _manual, 'form': {}},
          ],
        };
      case 'routes/set':
        if (refuse != null) throw ControlFailed(-32000, refuse!);
        made['${params['name']}'] = {...(params['settings']! as Map).cast<String, Object?>()};
        if (params.containsKey('share_with')) shared['${params['name']}'] = [for (final each in params['share_with']! as List) '$each'];
        return {'route': {'name': params['name']}, 'restart': true};
      case 'routes/default':
        defaultRoute = '${params['name']}';
        return {'default': defaultRoute, 'restart': true};
      case 'routes/remove':
        made.remove('${params['name']}');
        return {'removed': true, 'restart': true};
      case 'accounts/set_route':
        final route = params['route'];
        if (route == null) {
          accountRoutes.remove(params['account']);
        } else {
          accountRoutes['${params['account']}'] = '$route';
        }
        return {'account': params['account'], 'route': route, 'restart': true};
      case 'routes/unlock':
        if (params['answer'] == 'wrong') throw ControlFailed(-32002, 'route corp: the passphrase does not open the identity');
        unlocked.add('${params['name']}');
        return {'name': params['name'], 'unlocked': true};
      case 'routes/lock':
        final was = unlocked.remove('${params['name']}');
        return {'name': params['name'], 'was_unlocked': was};
      case 'routes/test':
        return {'ok': true, 'url': 'https://tools.example/', 'via': ['http://proxy.corp:8080'], 'direct': false, 'millis': 12};
    }
    throw ControlFailed(-32601, 'no method $method');
  }

  List<Map<String, Object?>> called(String method) => [for (final (name, params) in calls) if (name == method) params];
}

void main() {
  test('a session names the link its connection answered on only once a route is unlocked here', () async {
    final scripted = ScriptedRoutes()..asking.add('corp');
    final routes = NetworkRoutes(scripted.call);
    await routes.refresh();
    expect(routes.link, 7);
    expect(routes.sessionMeta, isEmpty, reason: 'nothing unlocked, nothing to reach');
    await routes.unlock('corp', 'open sesame');
    expect(routes.sessionMeta, {linkMeta: 7});
    await routes.lock('corp');
    expect(routes.sessionMeta, isEmpty);
  });

  Future<ScriptedRoutes> open(WidgetTester tester, {ScriptedRoutes? scripted}) async {
    final host = scripted ?? ScriptedRoutes();
    await openSettings(tester, section: 'network', size: const Size(1100, 2000), networkRoutes: NetworkRoutes(host.call));
    await tester.pumpAndSettle();
    return host;
  }

  testWidgets('lists the routes, the host\'s badged, with where each is used and what is wrong with it', (tester) async {
    await open(tester);
    expect(find.byKey(const Key('route system')), findsOneWidget);
    expect(find.byKey(const Key('route direct')), findsOneWidget);
    expect(find.byKey(const Key('route corp')), findsOneWidget);
    expect(find.byKey(const Key('route-default system')), findsOneWidget);
    expect(find.byKey(const Key('route-default corp')), findsNothing);
    expect(find.textContaining('Accounts: work'), findsOneWidget);
    expect(find.byKey(const Key('route-issue corp')), findsOneWidget);
    // The routes every host has are neither edited nor removed.
    expect(find.byKey(const Key('route-edit system')), findsNothing);
    expect(find.byKey(const Key('route-remove direct')), findsNothing);
    expect(find.byKey(const Key('route-edit corp')), findsOneWidget);
  });

  testWidgets('a route a provider found that the host does not offer is listed with the reason', (tester) async {
    final scripted = ScriptedRoutes()
      ..leftOut.addAll([
        {'name': 'corp', 'provider': 'finder', 'why': '[network.routes] has a route of this name, which is the one used'},
        {'provider': 'other', 'why': 'it could not say what it finds: no access'},
      ]);
    await open(tester, scripted: scripted);
    expect(find.descendant(of: find.byKey(const Key('route-left-out 0')), matching: find.text('corp')), findsOneWidget);
    expect(find.text('Not used. Found by finder: [network.routes] has a route of this name, which is the one used'), findsOneWidget);
    expect(find.descendant(of: find.byKey(const Key('route-left-out 1')), matching: find.text('other')), findsOneWidget);
    expect(find.text('Not used. Found by other: it could not say what it finds: no access'), findsOneWidget);
  });

  testWidgets('a route that asks for an unlock is answered in place, the answer is cleared once the host has it, and it can be locked again', (tester) async {
    final scripted = ScriptedRoutes()..asking.add('corp');
    await open(tester, scripted: scripted);
    // Only the route that asks has the button; the routes that ask nothing do not.
    expect(find.byKey(const Key('route-unlock system')), findsNothing);
    expect(find.byKey(const Key('route-unlock corp')), findsOneWidget);
    await tester.tap(find.byKey(const Key('route-unlock corp')));
    await tester.pumpAndSettle();
    expect(find.text('Passphrase of the office identity'), findsOneWidget);
    final field = tester.widget<TextField>(find.byKey(const Key('route-unlock-field corp')));
    expect(field.obscureText, isTrue);
    await tester.enterText(find.byKey(const Key('route-unlock-field corp')), 'open sesame');
    await tester.tap(find.byKey(const Key('route-unlock-submit corp')));
    await tester.pumpAndSettle();
    expect(scripted.called('routes/unlock').single, {'name': 'corp', 'answer': 'open sesame'});
    expect(find.byKey(const Key('route-unlock-dialog corp')), findsNothing);
    expect(find.byKey(const Key('route-lock corp')), findsOneWidget);
    expect(find.byKey(const Key('route-unlock corp')), findsNothing);
    expect(find.textContaining('unlocked on this connection'), findsOneWidget);

    await tester.tap(find.byKey(const Key('route-lock corp')));
    await tester.pumpAndSettle();
    expect(scripted.called('routes/lock').single, {'name': 'corp'});
    expect(find.byKey(const Key('route-unlock corp')), findsOneWidget);
  });

  testWidgets('a refused answer is shown in the host\'s words and the dialog keeps what was typed', (tester) async {
    final scripted = ScriptedRoutes()..asking.add('corp');
    await open(tester, scripted: scripted);
    await tester.tap(find.byKey(const Key('route-unlock corp')));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('route-unlock-field corp')), 'wrong');
    await tester.tap(find.byKey(const Key('route-unlock-submit corp')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('route-unlock-problem corp')), findsOneWidget);
    expect(find.textContaining('does not open the identity'), findsOneWidget);
    expect(find.byKey(const Key('route-unlock-dialog corp')), findsOneWidget);
    expect(tester.widget<TextField>(find.byKey(const Key('route-unlock-field corp'))).controller!.text, 'wrong');
    expect(scripted.unlocked, isEmpty);
  });

  testForm('a route is made from its provider\'s form as one call, and made the default', (tester) async {
    final host = await open(tester);
    await tester.tap(find.byKey(const Key('add-route')));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('route-name')), 'socks');
    await tester.enterText(find.byKey(const Key('form-field-all_proxy')), 'socks5://proxy:1080');
    await tester.tap(find.byKey(const Key('route-save')));
    await tester.pumpAndSettle();
    expect(host.called('routes/set').single, {'name': 'socks', 'provider': 'manual', 'settings': {'all_proxy': 'socks5://proxy:1080'}});
    expect(find.byKey(const Key('route socks')), findsOneWidget);

    await tester.tap(find.byKey(const Key('route-make-default socks')));
    await tester.pumpAndSettle();
    expect(host.called('routes/default').single, {'name': 'socks'});
    expect(find.byKey(const Key('route-default socks')), findsOneWidget);
  });

  testWidgets('a new default is told from the one in force until the host restarts, in both languages', (tester) async {
    final host = await open(tester);
    await tester.tap(find.byKey(const Key('route-make-default corp')));
    await tester.pumpAndSettle();
    expect(host.called('routes/default').single, {'name': 'corp'});
    Finder inRoute(String name, String words) => find.descendant(of: find.byKey(Key('route $name')), matching: find.textContaining(words));
    expect(inRoute('corp', 'Default after a restart'), findsOneWidget);
    expect(inRoute('corp', 'The host'), findsNothing, reason: 'the host does not leave by it yet');
    expect(inRoute('system', 'In use until a restart'), findsOneWidget);
    expect(inRoute('system', 'The host'), findsOneWidget);
    expect(find.byKey(const Key('route-make-default system')), findsOneWidget, reason: 'the change can be taken back');

    for (final language in const ['en', 'es']) {
      final routes = NetworkRoutes(host.call);
      await routes.refresh();
      await tester.pumpWidget(MaterialApp(
        home: AppTextHost(key: ValueKey(language), language: language, child: AccountRouteDialog(account: 'work', current: null, routes: routes)),
      ));
      await tester.pumpAndSettle();
      final row = find.byKey(const Key('account-route-pick default'));
      final spanish = language == 'es';
      expect(find.descendant(of: row, matching: find.text(spanish ? 'Usar la predeterminada (system)' : 'Use the default (system)')), findsOneWidget);
      expect(find.descendant(of: row, matching: find.text(spanish ? 'corp cuando el anfitrión se reinicie' : 'corp once the host restarts')), findsOneWidget);
      expect(find.textContaining(spanish ? 'sin reiniciar' : 'with no restart'), findsOneWidget, reason: 'an account moves at its next request');
    }
  });

  testWidgets('the scopes a route is shared with are written as a list, and cleared by emptying the field', (tester) async {
    final host = await open(tester);
    await tester.tap(find.byKey(const Key('route-edit corp')));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('route-share-with')), 'account:work, session:*');
    await tester.tap(find.byKey(const Key('route-save')));
    await tester.pumpAndSettle();
    expect(host.called('routes/set').last['share_with'], ['account:work', 'session:*']);
    await tester.tap(find.byKey(const Key('route-edit corp')));
    await tester.pumpAndSettle();
    expect(tester.widget<TextField>(find.byKey(const Key('route-share-with'))).controller!.text, 'account:work, session:*');
    await tester.enterText(find.byKey(const Key('route-share-with')), '');
    await tester.tap(find.byKey(const Key('route-save')));
    await tester.pumpAndSettle();
    expect(host.called('routes/set').last['share_with'], <String>[]);
  });

  testWidgets('the host\'s refusal of a route is shown in its own words and nothing is made', (tester) async {
    final host = await open(tester, scripted: ScriptedRoutes(refuse: 'name a proxy: http_proxy, https_proxy or all_proxy'));
    await tester.tap(find.byKey(const Key('add-route')));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('route-name')), 'empty');
    await tester.tap(find.byKey(const Key('route-save')));
    await tester.pumpAndSettle();
    expect(find.text('name a proxy: http_proxy, https_proxy or all_proxy'), findsOneWidget);
    expect(host.made.containsKey('empty'), isFalse);
  });

  testWidgets('a route is tried, and removed only after asking', (tester) async {
    final host = await open(tester);
    await tester.tap(find.byKey(const Key('route-test-run corp')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('route-test corp')), findsOneWidget);
    expect(find.textContaining('http://proxy.corp:8080'), findsOneWidget);

    await tester.tap(find.byKey(const Key('route-remove corp')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('remove-route')), findsOneWidget);
    expect(find.textContaining('Accounts: work'), findsWidgets, reason: 'the dialog names what uses it');
    await tester.tap(find.text('Keep it'));
    await tester.pumpAndSettle();
    expect(host.called('routes/remove'), isEmpty);
    await tester.tap(find.byKey(const Key('route-remove corp')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('remove-route-confirm')));
    await tester.pumpAndSettle();
    expect(host.called('routes/remove').single, {'name': 'corp'});
    expect(find.byKey(const Key('route corp')), findsNothing);
  });

  testForm('an account is given a route from its menu, and taken back to the host\'s', (tester) async {
    final host = ScriptedRoutes();
    final routes = NetworkRoutes(host.call);
    await routes.refresh();
    final accountsHost = FakeAccountsHost(accounts: [account('work')]);
    final controller = AccountsController(host: accountsHost, config: () => const CanoaConfig(), change: (edit) async {});
    tester.view.physicalSize = const Size(900, 1400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: SingleChildScrollView(child: AccountsSection(controller: controller, routes: routes)))));
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const Key('account-menu work')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('account-route work')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('account-route-dialog')), findsOneWidget);
    expect(find.text('Use the default (system)'), findsOneWidget);
    await tester.tap(find.byKey(const Key('account-route-pick corp')));
    await tester.pumpAndSettle();
    expect(host.called('accounts/set_route').single, {'account': 'work', 'route': 'corp'});
    expect(host.accountRoutes, {'work': 'corp'});

    // Taken back: the empty pick says the host's own.
    await tester.tap(find.byKey(const Key('account-menu work')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('account-route work')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('account-route-pick default')));
    await tester.pumpAndSettle();
    expect(host.called('accounts/set_route').last, {'account': 'work', 'route': null});
    expect(host.accountRoutes, isEmpty);
  });

  group('scenes', () {
    setUpAll(() => goldenFileComparator = PlatformTolerant(Uri.file('${Directory.current.path}/test/network_routes_test.dart')));

    for (final (label, size) in [('desktop', const Size(1100, 1300)), ('phone', const Size(390, 1500))]) {
      testWidgets('Settings > Network at $label width: the routes under Proxy, then Connection', (tester) async {
        await openSettings(tester, section: 'network', size: size, networkRoutes: NetworkRoutes(ScriptedRoutes().call));
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull);
        await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/settings_network_$label.png'));
      });
    }

    testForm('the route an account leaves by, chosen from its menu', (tester) async {
      final routes = NetworkRoutes(ScriptedRoutes().call);
      await routes.refresh();
      final controller = AccountsController(host: FakeAccountsHost(accounts: [account('work')]), config: () => const CanoaConfig(), change: (edit) async {});
      tester.view.physicalSize = const Size(900, 700);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(MaterialApp(home: Scaffold(body: SingleChildScrollView(child: AccountsSection(controller: controller, routes: routes)))));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('account-menu work')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('account-route work')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('account-route-dialog')), findsOneWidget);
      await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/account_route_dialog_desktop.png'));
    });
  });


  test('a profile\'s route pick offers the host\'s routes by name, the host\'s own marked', () {
    final choices = NetworkRouteChoices();
    expect(choices.choices, isEmpty, reason: 'nothing asked yet');
    choices.adopt({
      'routes': [
        {'name': 'system', 'title': 'System', 'default': false, 'in_force': true},
        {'name': 'corp', 'title': 'Manual proxy', 'default': true, 'in_force': false},
      ],
    });
    expect([for (final each in choices.choices) each.value], ['system', 'corp']);
    expect(choices.choices.first.detail, 'System · the host\'s route');
    choices.failed();
    expect(choices.choices, isEmpty);
  });
}
