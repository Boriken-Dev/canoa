// Settings as a list and what is chosen in it: beside each other from 760 wide, the section a page over the list below it, and the
// person's place kept while the width changes.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/settings_fixture.dart';

final _nav = find.byKey(const Key('settings-nav-appearance'));
final _general = find.byKey(const Key('settings-section-general'));

Future<void> _width(WidgetTester tester, double width) async {
  await tester.binding.setSurfaceSize(Size(width, 900));
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('759 is the list alone, 760 the list beside the first section: the break is where the page always had it', (tester) async {
    await openSettings(tester, size: const Size(759, 900));
    expect(_nav, findsOneWidget);
    expect(_general, findsNothing, reason: 'below 760 a section is a page the person opens');
    expect(find.byKey(const Key('settings-back')), findsNothing);

    await _width(tester, 760);
    expect(_nav, findsOneWidget);
    expect(_general, findsOneWidget, reason: 'nothing chosen: the first section is drawn beside the list');
    expect(find.byKey(const Key('settings-back')), findsNothing);

    await _width(tester, 759);
    expect(_general, findsNothing);
  });

  testWidgets('back and Escape leave a section that is a page; beside the list neither leaves anything', (tester) async {
    await openSettings(tester, size: const Size(390, 844));
    await goTo(tester, 'appearance');
    expect(find.byKey(const Key('settings-section-appearance')), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('settings-section-appearance')), findsNothing, reason: 'Escape is back');
    expect(_nav.hitTestable(), findsOneWidget);

    await goTo(tester, 'appearance');
    await tester.tap(find.byKey(const Key('settings-back')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('settings-section-appearance')), findsNothing);

    await _width(tester, 1100);
    await goTo(tester, 'appearance');
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('settings-section-appearance')), findsOneWidget, reason: 'beside the list it is no page to leave');
  });

  testWidgets('the search narrows the list at both widths, and a section chosen stays while the list still has it', (tester) async {
    await openSettings(tester, size: const Size(1100, 900));
    await goTo(tester, 'appearance');
    await tester.enterText(find.byKey(const Key('settings-search')), 'zzzz-nothing');
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('settings-no-match')), findsOneWidget);
    expect(find.byKey(const Key('settings-section-appearance')), findsNothing);
    await tester.enterText(find.byKey(const Key('settings-search')), 'appearance');
    await tester.pumpAndSettle();
    expect(_nav, findsOneWidget);
    expect(find.byKey(const Key('settings-section-appearance')), findsOneWidget);

    await _width(tester, 390);
    expect(find.byKey(const Key('settings-search')), findsOneWidget);
    expect(find.byKey(const Key('settings-section-appearance')), findsOneWidget, reason: 'the choice goes with the width');
  });

  testWidgets('a section opened by link is the one shown beside the list, and the page at phone width', (tester) async {
    await openSettings(tester, section: 'appearance', size: const Size(1100, 900));
    expect(find.byKey(const Key('settings-section-appearance')), findsOneWidget);
    expect(_general, findsNothing);
    expect(_nav, findsOneWidget);

    await openSettings(tester, section: 'appearance', size: const Size(390, 844));
    expect(find.byKey(const Key('settings-section-appearance')), findsOneWidget);
    expect(find.byKey(const Key('settings-back')), findsOneWidget);
    await tester.tap(find.byKey(const Key('settings-back')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('settings-section-appearance')), findsNothing);
    expect(_nav.hitTestable(), findsOneWidget);
  });

  testWidgets('a field half written stays while the width crosses 760 and back', (tester) async {
    await openSettings(tester, size: const Size(1100, 1800), hostWorkspacePreview: (template) async => '/host/example');
    await goTo(tester, 'general');
    final field = find.byKey(const Key('settings-workspace'));
    await tester.enterText(field, '/half/written');
    await tester.pumpAndSettle();

    await _width(tester, 700);
    expect(find.byKey(const Key('settings-back')), findsOneWidget, reason: 'the section is a page now');
    expect(tester.widget<TextField>(field).controller!.text, '/half/written');

    await _width(tester, 1100);
    expect(find.byKey(const Key('settings-back')), findsNothing);
    expect(tester.widget<TextField>(field).controller!.text, '/half/written');
  });
}
