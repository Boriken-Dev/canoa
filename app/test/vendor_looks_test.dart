// Every family but Canoa's and the terminal's comes from the host's `looks/list`: a document with an unknown and a missing token still
// builds a theme, a family the host does not list is kept as the config wrote it and draws in Canoa's look with the reason said in
// Appearance, and a family some other agent brings is offered like the rest.
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/settings/app_sections.dart';
import 'package:canoa/settings/settings_controller.dart';
import 'package:canoa/theme/look.dart';
import 'package:canoa/theme/vendor_looks.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/vendor_looks_fixture.dart';

Map<String, Object?> _document({Map<String, Object?> dark = const {}, Map<String, Object?>? light}) => {
  'looks': [
    {'id': 'claude', 'label': 'Claude', 'vendor': 'claude', 'dark': dark, 'light': ?light},
  ],
};

void main() {
  tearDown(listCrateLooks);

  test('a document with an unknown and a missing token builds a theme that takes Canoa\'s value for the missing one', () {
    vendorLooks.adopt(_document(dark: {'accent': '#102030', 'nonsense': '#FFFFFF', 'text': 'not a colour', 'radius': 21}));
    final canoa = canoaLook.side(Brightness.dark);
    final look = lookNamed(claudeLook).side(Brightness.dark);
    expect(lookNamed(claudeLook).id, claudeLook);
    expect(look.tokens.accent, const Color(0xFF102030));
    expect(look.tokens.radius, 21);
    expect(look.tokens.bg, canoa.tokens.bg, reason: 'a token the document lacks');
    expect(look.tokens.text, canoa.tokens.text, reason: 'a token it holds in a form this app does not read');
    final theme = lookNamed(claudeLook).theme(Brightness.dark);
    expect(theme.colorScheme.primary, const Color(0xFF102030));
    expect(theme.extension<LookTokens>()!.bg, canoa.tokens.bg);
    expect(theme.scaffoldBackgroundColor, canoa.tokens.bg);
  });

  test('a brightness the document lacks draws in Canoa\'s look', () {
    vendorLooks.adopt(_document(dark: {'accent': '#102030'}));
    expect(lookNamed(claudeLook).side(Brightness.light).tokens.accent, canoaLook.side(Brightness.light).tokens.accent);
  });

  test('before a host answers, and for a host that lists no such family, Claude and ChatGPT draw as Canoa and say why', () {
    vendorLooks.clear();
    for (final id in [claudeLook, chatgptLook]) {
      expect(lookNamed(id).side(Brightness.dark).tokens.accent, canoaLook.side(Brightness.dark).tokens.accent);
      expect(vendorLooks.fallbackReason(id), contains('has not answered'));
    }
    expect(vendorLooks.fallbackReason(canoaLookId), isNull);
    expect(vendorLooks.fallbackReason(terminalLookId), isNull);
    vendorLooks.adopt(_document());
    expect(vendorLooks.fallbackReason(chatgptLook), contains('lists no chatgpt'));
    expect(vendorLooks.fallbackReason(claudeLook), isNull);
    vendorLooks.clear();
    vendorLooks.failed('no link');
    expect(vendorLooks.fallbackReason(claudeLook), contains('no link'));
  });

  test('a host cannot replace the built-in looks', () {
    vendorLooks.adopt({
      'looks': [
        {'id': 'canoa', 'vendor': 'canoa', 'dark': {'accent': '#102030'}},
        {'id': 'terminal', 'vendor': 'terminal', 'dark': {'accent': '#102030'}},
      ],
    });
    expect(canoaLook.side(Brightness.dark).tokens.accent, isNot(const Color(0xFF102030)));
    expect(terminalLook.side(Brightness.dark).tokens.accent, isNot(const Color(0xFF102030)));
  });

  test('the crates\' documents draw the families with their own accents and shapes', () {
    final accents = {for (final id in allLooks) lookNamed(id).side(Brightness.dark).tokens.accent};
    expect(accents.length, allLooks.length);
    expect(lookNamed(chatgptLook).side(Brightness.dark).tokens.controlRadius, 20);
    expect(vendorLooks.familyOfVendor('codex'), chatgptLook);
  });

  testWidgets('Appearance says why a family it cannot draw yet is shown as Canoa', (tester) async {
    vendorLooks.clear();
    final controller = SettingsController(config: const CanoaConfig(look: claudeLook), apply: (c) async => c);
    await tester.pumpWidget(MaterialApp(theme: canoaLook.theme(Brightness.dark), home: Scaffold(body: SingleChildScrollView(child: AppearanceSection(controller: controller)))));
    expect(find.byKey(const Key('settings-look-fallback')), findsOneWidget);
    listCrateLooks();
    await tester.pump();
    expect(find.byKey(const Key('settings-look-fallback')), findsNothing);
  });

  test('a family the host lists that this app has never heard of is offered, drawn and read from the config', () {
    vendorLooks.adopt({
      'looks': [
        {'id': 'gizmo', 'label': 'Gizmo', 'vendor': 'gizmo', 'dark': {'accent': '#0A0B0C'}},
      ],
    });
    expect(vendorLooks.families.map(vendorLooks.labelOf), ['Gizmo']);
    const gizmo = 'gizmo';
    expect(lookNamed(gizmo).side(Brightness.dark).tokens.accent, const Color(0xFF0A0B0C));
    expect(vendorLooks.familyOfVendor('gizmo'), gizmo);
    expect(CanoaConfig.parse('[appearance]\nlook = "gizmo"\n').look, gizmo);
  });

  test('a config naming a family the host does not list keeps it as written and draws Canoa\'s look', () {
    vendorLooks.adopt(_document());
    final config = CanoaConfig.parse('[appearance]\nlook = "elsewhere"\n');
    expect(config.look, 'elsewhere');
    expect(CanoaConfig.parse(config.encode()).look, 'elsewhere');
    expect(lookNamed(config.look).side(Brightness.dark).tokens.accent, canoaLook.side(Brightness.dark).tokens.accent);
    expect(vendorLooks.fallbackReason(config.look), contains('lists no elsewhere'));
    expect(() => CanoaConfig.parse('[appearance]\nlook = "Not An Id"\n'), throwsFormatException);
  });

  testWidgets('the Family choice lists Canoa, the terminal and each family the host listed, and the one the config names', (tester) async {
    vendorLooks.adopt({
      'looks': [
        {'id': 'gizmo', 'label': 'Gizmo', 'vendor': 'gizmo'},
      ],
    });
    final controller = SettingsController(config: const CanoaConfig(look: 'elsewhere'), apply: (c) async => c);
    await tester.pumpWidget(MaterialApp(theme: canoaLook.theme(Brightness.dark), home: Scaffold(body: SingleChildScrollView(child: AppearanceSection(controller: controller)))));
    await tester.tap(find.byKey(const Key('settings-look')));
    await tester.pumpAndSettle();
    for (final label in ['Canoa', 'Terminal', 'Gizmo', 'elsewhere']) {
      expect(find.text(label), findsWidgets, reason: label);
    }
    expect(find.text('Claude'), findsNothing, reason: 'a host that lists no Claude family offers none');
  });
}
