// The dialog that asks before something is removed, as the tests answer it.
import 'package:caney/shell.dart' show HeldBack, ShellDialog;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

Finder get removalDialog => find.byType(ShellDialog);

/// Presses the button that removes, which takes no press in the dialog's first half second.
Future<void> agreeToRemove(WidgetTester tester) async {
  await tester.pump(const Duration(milliseconds: 600));
  await tester.tap(find.descendant(of: find.byType(HeldBack), matching: find.byType(FilledButton)));
}

/// Presses the button that keeps.
Future<void> keepIt(WidgetTester tester) => tester.tap(find.descendant(of: removalDialog, matching: find.byType(TextButton)).last);
