// What Enter in a one-line box does, outside the form's own dialog.

import 'package:caney_forms/caney_forms.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'support.dart';

Future<void> _enter(WidgetTester tester) async {
  await tester.enterText(find.byKey(const Key('form-field-name')), 'a');
  await tester.testTextInput.receiveAction(TextInputAction.done);
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('on a page Enter saves where the app asks for it', (
    tester,
  ) async {
    var saves = 0;
    Future<void> show(ValueChanged<BuildContext>? onEnter) async {
      await tester.pumpWidget(const SizedBox());
      final model = draftOf(oneField);
      await pushPage(
        tester,
        (_) => CaneyForm(
          model: model,
          fills: true,
          onEnter: onEnter,
          onSave: (_) {
            saves++;
            return {};
          },
        ),
      );
      await _enter(tester);
    }

    await show(null);
    expect(saves, 0);
    await show(CaneyForm.save);
    expect(saves, 1);
  });

  testWidgets('a form under the app\'s own button does the app\'s step', (
    tester,
  ) async {
    var entered = 0;
    final model = draftOf(oneField);
    await pushPage(
      tester,
      (_) => CaneyForm(model: model, onEnter: (_) => entered++),
    );
    await _enter(tester);
    expect(entered, 1);
  });
}
