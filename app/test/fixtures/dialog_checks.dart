import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

/// What a dialog that holds a form does at [width] with text at 200%: it fits with its actions in view, Escape closes it while
/// nothing is written, and once [write] has put something in it Escape asks first and a press on Keep editing leaves it as it was.
/// [open] opens it from where the page is, and [action] is its main button.
Future<void> checkFormDialog(
  WidgetTester tester, {
  required double width,
  required Future<void> Function() open,
  required Finder dialog,
  required Finder action,
  required Future<void> Function() write,
}) async {
  await tester.binding.setSurfaceSize(Size(width, 1000));
  tester.platformDispatcher.textScaleFactorTestValue = 2;
  addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
  addTearDown(() => tester.binding.setSurfaceSize(null));
  await tester.pumpAndSettle();
  // What the page under the dialog does at this width is not what is looked at.
  while (tester.takeException() != null) {}
  await open();
  await tester.pumpAndSettle();
  expect(dialog, findsOneWidget);
  expect(action.hitTestable(), findsOneWidget, reason: 'the actions stay in view however long the text');
  final trouble = tester.takeException();
  expect(trouble is FlutterError ? trouble.toStringDeep() : trouble, isNull, reason: 'no overflow');

  await tester.sendKeyEvent(LogicalKeyboardKey.escape);
  await tester.pumpAndSettle();
  expect(dialog, findsNothing, reason: 'nothing written: Escape closes it');

  await open();
  await tester.pumpAndSettle();
  await write();
  await tester.pumpAndSettle();
  await tester.sendKeyEvent(LogicalKeyboardKey.escape);
  await tester.pumpAndSettle();
  expect(find.text('Discard what you wrote?'), findsOneWidget);
  expect(dialog, findsOneWidget, reason: 'asked, not closed');
  await tester.tap(find.text('Keep editing'));
  await tester.pumpAndSettle();
  expect(find.text('Discard what you wrote?'), findsNothing);
  expect(dialog, findsOneWidget);

  await tester.sendKeyEvent(LogicalKeyboardKey.escape);
  await tester.pumpAndSettle();
  await tester.tap(find.byKey(const Key('dialog-discard')));
  await tester.pumpAndSettle();
  expect(dialog, findsNothing);
}

/// Scrolls the page [target] is in until it shows, then taps it. What the page itself says of its layout at this width and text size
/// is dropped before the tap, so that what is left to find afterwards is the dialog's.
Future<void> revealAndTap(WidgetTester tester, Finder target) async {
  final scrollable = find.ancestor(of: target, matching: find.byType(Scrollable)).first;
  await tester.scrollUntilVisible(target, 300, scrollable: scrollable);
  await tester.pump();
  while (tester.takeException() != null) {}
  await tester.tap(target);
}
