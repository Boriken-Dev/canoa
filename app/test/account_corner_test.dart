import 'dart:io' show Directory;
import 'dart:convert' show base64Decode;

import 'package:canoa/l10n/app_text.dart';
import 'package:canoa/shell/account_corner.dart';
import 'package:canoa/shell/rail_foot.dart';
import 'package:caney/shell.dart' show AppSection, SectionRail;
import 'package:canoa/theme/look.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/store_fixtures.dart' show PlatformTolerant;

final _sections = [AppSection(id: 'conversations', label: 'Conversations', icon: Icons.chat_bubble_outline, main: (_) => const SizedBox())];

Future<void> _show(
  WidgetTester tester, {
  String? account,
  String? detail,
  ImageProvider? avatar,
  Future<void> Function()? onSignOut,
  VoidCallback? onSwitchUser,
  List<AccountMenuItem> extra = const [],
  Size size = const Size(1280, 800),
  String language = 'en',
}) async {
  await tester.binding.setSurfaceSize(size);
  addTearDown(() => tester.binding.setSurfaceSize(null));
  await tester.pumpWidget(MaterialApp(
    theme: themeFor(LookId.canoa, Brightness.dark),
    home: AppTextHost(
      language: language,
      child: Scaffold(
        body: Row(children: [
          SectionRail(
            sections: _sections,
            selected: 'conversations',
            onSelect: (_) {},
            foot: RailFoot(
              account: account,
              accountDetail: detail,
              avatar: avatar,
              onSignOut: onSignOut,
              onSwitchUser: onSwitchUser,
              accountItems: extra,
            ),
          ),
          const Expanded(child: SizedBox()),
        ]),
      ),
    ),
  ));
  await tester.pump();
}

Future<void> _open(WidgetTester tester) async {
  await tester.tap(find.byKey(const ValueKey('account')));
  await tester.pumpAndSettle();
}

/// The ids of the menu's rows, in the order they are drawn.
List<String> _items(WidgetTester tester) => [
  for (final element in find.byWidgetPredicate((w) => w.key is ValueKey && '${(w.key as ValueKey).value}'.startsWith('account-menu ')).evaluate())
    '${(element.widget.key as ValueKey).value}'.substring('account-menu '.length),
];

void main() {
  setUpAll(() => goldenFileComparator = PlatformTolerant(Uri.file('${Directory.current.path}/test/account_corner_test.dart')));

  group('initials', () {
    test('come from the first and last word of a name', () {
      expect(accountInitials('Ana Rivera'), 'AR');
      expect(accountInitials('Ana M. Ortiz Vega'), 'AV');
      expect(accountInitials('  ana  '), 'A');
    });

    test('come from the local part of an email address', () {
      expect(accountInitials('ana.rivera@example.org'), 'AR');
      expect(accountInitials('canoatesta@example.org'), 'C');
      expect(accountInitials('mary_ann-lee+tag@example.org'), 'ML');
    });

    test('are none where there is no letter to draw', () {
      expect(accountInitials(null), isNull);
      expect(accountInitials(''), isNull);
      expect(accountInitials('1234 5678'), isNull);
    });
  });

  group('the corner', () {
    testWidgets('draws the initials of the signed-in person', (tester) async {
      await _show(tester, account: 'ana.rivera@example.org');
      expect(find.descendant(of: find.byKey(const ValueKey('account-circle')), matching: find.text('AR')), findsOneWidget);
    });

    testWidgets('draws a person outline where nobody is known', (tester) async {
      await _show(tester);
      expect(find.descendant(of: find.byKey(const ValueKey('account-circle')), matching: find.byIcon(Icons.person_outline)), findsOneWidget);
    });

    testWidgets('draws the picture in place of the initials when one is known', (tester) async {
      await _show(tester, account: 'ana.rivera@example.org', avatar: MemoryImage(_pixel));
      expect(find.text('AR'), findsNothing);
    });

    testWidgets('the sign-out icon is gone from the rail', (tester) async {
      await _show(tester, account: 'canoatesta', onSignOut: () async {});
      expect(find.byKey(const ValueKey('sign-out')), findsNothing);
      expect(find.byIcon(Icons.logout_rounded), findsNothing);
    });
  });

  group('the menu', () {
    testWidgets('behind a portal it names who is signed in and where, and has Switch user and Sign out', (tester) async {
      await _show(tester, account: 'canoatesta', detail: 'portal.example.org', onSignOut: () async {}, onSwitchUser: () {});
      await _open(tester);
      expect(find.text('canoatesta'), findsWidgets);
      expect(find.text('portal.example.org'), findsOneWidget);
      expect(_items(tester), ['who', 'switch', 'sign-out']);
      expect(find.text('Switch user'), findsOneWidget);
      expect(find.text('Sign out'), findsOneWidget);
    });

    testWidgets('on the desktop it names this computer and has no entry that has no meaning there', (tester) async {
      await _show(tester);
      await _open(tester);
      expect(find.text('This computer'), findsOneWidget);
      expect(_items(tester), ['who']);
    });

    testWidgets('Sign out runs the sign-out and closes the menu', (tester) async {
      var signedOut = 0;
      await _show(tester, account: 'canoatesta', onSignOut: () async => signedOut++);
      await _open(tester);
      await tester.tap(find.byKey(const ValueKey('account-menu sign-out')));
      await tester.pumpAndSettle();
      expect(signedOut, 1);
      expect(find.byKey(const ValueKey('account-menu sign-out')), findsNothing);
    });

    testWidgets('Switch user runs its callback and does not sign out', (tester) async {
      var switched = 0;
      var signedOut = 0;
      await _show(tester, account: 'canoatesta', onSignOut: () async => signedOut++, onSwitchUser: () => switched++);
      await _open(tester);
      await tester.tap(find.byKey(const ValueKey('account-menu switch')));
      await tester.pumpAndSettle();
      expect((switched, signedOut), (1, 0));
    });

    testWidgets('takes more entries between Switch user and Sign out', (tester) async {
      var chosen = 0;
      await _show(
        tester,
        account: 'canoatesta',
        onSignOut: () async {},
        onSwitchUser: () {},
        extra: [AccountMenuItem(id: 'profile', label: 'Profile', symbol: 'settings', onSelected: () => chosen++)],
      );
      await _open(tester);
      expect(_items(tester), ['who', 'switch', 'profile', 'sign-out']);
      await tester.tap(find.byKey(const ValueKey('account-menu profile')));
      await tester.pumpAndSettle();
      expect(chosen, 1);
    });

    testWidgets('speaks Spanish', (tester) async {
      await _show(tester, account: 'canoatesta', onSignOut: () async {}, onSwitchUser: () {}, language: 'es');
      await _open(tester);
      expect(find.text('Cambiar de usuario'), findsOneWidget);
      expect(find.text('Cerrar sesión'), findsOneWidget);
    });
  });

  group('goldens', () {
    testWidgets('the menu behind a portal at desktop width', (tester) async {
      await _show(tester, account: 'ana.rivera@example.org', detail: 'canoa.example.org', onSignOut: () async {}, onSwitchUser: () {});
      await _open(tester);
      await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/account_menu_portal_desktop.png'));
    });

    testWidgets('the menu behind a portal at phone width', (tester) async {
      await _show(tester, account: 'ana.rivera@example.org', detail: 'canoa.example.org', onSignOut: () async {}, onSwitchUser: () {}, size: const Size(390, 844));
      await _open(tester);
      await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/account_menu_portal_phone.png'));
    });

    testWidgets('the local app: a person outline and a menu naming this computer', (tester) async {
      await _show(tester);
      await _open(tester);
      await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/account_menu_local_desktop.png'));
    });
  });
}

/// A one-pixel PNG.
final _pixel = base64Decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==');
