import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

/// Opens the menu beside the button inside [within] (or the only one on the page) and chooses "See what changes first".
Future<void> seeFirst(WidgetTester tester, {Finder? within, bool settle = true}) async {
  final arrow = within == null
      ? find.byKey(const Key('see-first-arrow'))
      : find.descendant(of: within, matching: find.byKey(const Key('see-first-arrow')));
  await tester.ensureVisible(arrow.first);
  await tester.pumpAndSettle();
  await tester.tap(arrow.first);
  await tester.pumpAndSettle();
  await tester.tap(find.byKey(const Key('see-first')));
  if (settle) {
    await tester.pumpAndSettle();
    return;
  }
  // What it opens may keep a spinner going, which pumpAndSettle would never see end.
  for (var i = 0; i < 10; i++) {
    await tester.pump(const Duration(milliseconds: 100));
  }
}

/// The same for the Update all button of a Store page.
Future<void> seeFirstUpdateAll(WidgetTester tester) => seeFirst(tester, within: find.byKey(const Key('store-update-all-split')));

/// Opens the menu beside [button] (the arrow in the row that holds it) and chooses "See what changes first".
Future<void> seeFirstOf(WidgetTester tester, Finder button) async {
  await tester.ensureVisible(button);
  await tester.pumpAndSettle();
  final row = find.ancestor(of: button, matching: find.byType(Row)).first;
  await seeFirst(tester, within: row, settle: false);
}
