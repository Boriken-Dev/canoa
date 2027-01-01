// What an app with a button of its own asks of a form.

import 'package:caney_forms/caney_forms.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'support.dart';

const _schema = {
  'type': 'object',
  'required': ['name'],
  'properties': {
    'name': {'type': 'string', 'title': 'Name'},
    'net': {
      'type': 'object',
      'title': 'Network',
      'properties': {
        'host': {'type': 'string', 'title': 'Host'},
      },
    },
  },
};

Finder _field(String path) => find.byKey(Key('form-field-$path'));

Future<(FormModel, CaneyFormController)> _show(
  WidgetTester tester, {
  Map<String, Object?>? value,
}) async {
  final model = draftOf(
    _schema,
    form: const {
      'fields': {
        'net': {'widget': 'pages'},
      },
    },
    value: value,
  );
  final controller = CaneyFormController();
  await pushPage(
    tester,
    (_) => CaneyForm(model: model, controller: controller, fills: true),
  );
  return (model, controller);
}

void main() {
  testWidgets('check says what a Save would, and goes to the first of it', (
    tester,
  ) async {
    final (model, controller) = await _show(tester);
    expect(controller.check(), isFalse);
    await tester.pumpAndSettle();
    expect(find.text('This is needed.'), findsOneWidget);
    expect(focusIn(_field('name')), isTrue);

    model.setValue('name', 'a');
    expect(controller.check(), isTrue);
    await tester.pumpAndSettle();
    expect(find.text('This is needed.'), findsNothing);
    expect(CaneyFormController().check(), isFalse, reason: 'no form has it');
  });

  testWidgets('the same problem shown again is shown again, and gone to', (
    tester,
  ) async {
    final (_, controller) = await _show(tester, value: {'name': 'a'});
    const problems = {'net.host': 'Enter it again.'};
    controller.show(problems);
    await tester.pumpAndSettle();
    expect(find.text('Enter it again.'), findsOneWidget);
    expect(focusIn(_field('net.host')), isTrue);

    await tester.enterText(_field('net.host'), 'b');
    await tester.pumpAndSettle();
    expect(find.text('Enter it again.'), findsNothing);

    controller.show(problems);
    await tester.pumpAndSettle();
    expect(find.text('Enter it again.'), findsOneWidget);
    expect(focusIn(_field('net.host')), isTrue);
  });
}
