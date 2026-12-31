// With `unsetChoice`, a flag that has a default is a switch all the same.

import 'package:caney_forms/caney_forms.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'support.dart';

const _schema = {
  'type': 'object',
  'properties': {
    'on': {'type': 'boolean', 'title': 'In use', 'default': true},
    'loud': {'type': 'boolean', 'title': 'Loud'},
  },
};

Finder _switchIn(String path) => find.descendant(
  of: find.byKey(Key('form-field-$path')),
  matching: find.byType(Switch),
);

void main() {
  Future<FormModel> show(
    WidgetTester tester, {
    bool unsetWithDefault = false,
    Map<String, String>? refused,
  }) async {
    final model = draftOf(_schema);
    await pushPage(
      tester,
      (_) => CaneyForm(
        model: model,
        fills: true,
        unsetChoice: true,
        unsetWithDefault: unsetWithDefault,
        onSave: (_) => refused ?? {},
      ),
    );
    return model;
  }

  testWidgets('it shows its default and writes nothing until touched', (
    tester,
  ) async {
    final model = await show(tester);
    expect(tester.widget<Switch>(_switchIn('on')).value, isTrue);
    expect(model.value(), isEmpty);
    // One with no default stays a choice of three.
    expect(_switchIn('loud'), findsNothing);
    expect(find.text('Not set'), findsOneWidget);

    await tester.tap(_switchIn('on'));
    await tester.pumpAndSettle();
    expect(model.value(), {'on': false});
  });

  testWidgets('a refusal goes to it', (tester) async {
    await show(tester, refused: {'on': 'Not here.'});
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(find.text('Not here.'), findsOneWidget);
    expect(focusIn(find.byKey(const Key('form-field-on'))), isTrue);
  });

  testWidgets('unsetWithDefault makes it a choice too', (tester) async {
    await show(tester, unsetWithDefault: true);
    expect(_switchIn('on'), findsNothing);
    expect(find.textContaining('Default: '), findsOneWidget);
  });
}
