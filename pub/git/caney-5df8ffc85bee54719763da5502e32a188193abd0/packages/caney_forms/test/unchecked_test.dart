// Fields left out of Save's check: a problem there stops nothing, and the app
// is told of it.

import 'package:caney_forms/caney_forms.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'support.dart';

const _schema = {
  'type': 'object',
  'required': ['name', 'key'],
  'properties': {
    'name': {'type': 'string', 'title': 'Name'},
    'key': {'type': 'string', 'title': 'Key'},
    'net': {
      'type': 'object',
      'title': 'Network',
      'properties': {
        'port': {'type': 'integer', 'title': 'Port', 'minimum': 1},
      },
    },
  },
};

void main() {
  testWidgets('a problem there neither stops Save nor shows, and is told', (
    tester,
  ) async {
    final model = draftOf(
      _schema,
      form: const {
        'fields': {
          'net': {'widget': 'pages'},
        },
      },
      value: {
        'name': 'a',
        'net': {'port': 0},
      },
    );
    var saves = 0;
    final told = <Map<String, String>>[];
    await pushPage(
      tester,
      (_) => CaneyForm(
        model: model,
        fills: true,
        unchecked: const {'key', 'net'},
        onUnchecked: told.add,
        onSave: (_) {
          saves++;
          return {};
        },
      ),
    );
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(saves, 1);
    expect(told.single.keys, ['key', 'net.port']);
    expect(find.byIcon(Icons.error_outline), findsNothing);
    expect(find.text('This is needed.'), findsNothing);

    // Put right, it is told so.
    model.setValue('key', 'k');
    model.setValue('net.port', 80);
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(told.last, isEmpty);
  });

  testWidgets('the rest is checked, and only it is shown', (tester) async {
    final model = draftOf(_schema);
    var saves = 0;
    final told = <Map<String, String>>[];
    Map<String, String>? refused;
    await pushPage(
      tester,
      (_) => CaneyForm(
        model: model,
        fills: true,
        unchecked: const {'key'},
        onUnchecked: told.add,
        onRefused: (problems) => refused = problems,
        onSave: (_) {
          saves++;
          return {};
        },
      ),
    );
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(saves, 0);
    expect(refused!.keys, ['name']);
    expect(told.single.keys, ['key']);
    expect(find.text('This is needed.'), findsOneWidget);
  });
}
