// A list of texts written in one box, an entry a line.

import 'package:caney_forms/caney_forms.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'support.dart';

const _schema = {
  'type': 'object',
  'properties': {
    'hosts': {
      'type': 'array',
      'title': 'Hosts',
      'description': 'One to a line.',
      'items': {'type': 'string', 'minLength': 3},
    },
    'tags': {
      'type': 'array',
      'title': 'Tags',
      'items': {'type': 'string'},
      'default': ['x', 'y'],
    },
    'kinds': {
      'type': 'array',
      'title': 'Kinds',
      'items': {
        'type': 'string',
        'enum': ['a', 'b'],
      },
    },
  },
};

Finder _box(String path) => find.byKey(Key('form-field-$path'));

String _text(WidgetTester tester, String path) =>
    tester.widget<TextField>(_box(path)).controller!.text;

void main() {
  Future<FormModel> show(
    WidgetTester tester, {
    bool textLines = true,
    Map<String, Object?>? form,
    Map<String, String>? refused,
  }) async {
    final model = draftOf(
      _schema,
      form: form,
      value: {
        'hosts': ['a.example', 'b.example'],
      },
    );
    await pushPage(
      tester,
      (_) => CaneyForm(
        model: model,
        fills: true,
        textLines: textLines,
        onSave: (_) => refused ?? {},
      ),
    );
    return model;
  }

  testWidgets('each line is an entry, blank ones none', (tester) async {
    final model = await show(tester);
    expect(_text(tester, 'hosts'), 'a.example\nb.example');
    expect(find.text('One to a line.'), findsOneWidget);
    await tester.enterText(_box('hosts'), ' c.example \n\n d.example\n');
    await tester.pumpAndSettle();
    expect(model.value()['hosts'], ['c.example', 'd.example']);
    // What is typed is left as typed.
    expect(_text(tester, 'hosts'), ' c.example \n\n d.example\n');

    // Another's write is shown.
    model.setValue('hosts', ['e.example']);
    await tester.pumpAndSettle();
    expect(_text(tester, 'hosts'), 'e.example');

    // One with choices is no box of lines.
    expect(
      find.descendant(of: find.byType(TextField), matching: find.text('Kinds')),
      findsNothing,
    );
  });

  testWidgets('a default is shown and not written', (tester) async {
    final model = await show(tester);
    expect(_text(tester, 'tags'), '');
    expect(
      tester.widget<TextField>(_box('tags')).decoration!.hintText,
      'Default: x, y',
    );
    expect(model.value().containsKey('tags'), isFalse);
    await tester.enterText(_box('tags'), 'z');
    await tester.enterText(_box('tags'), '');
    await tester.pumpAndSettle();
    expect(model.value()['tags'], isEmpty);
  });

  testWidgets('what is wrong with a line is said at the box, and gone to', (
    tester,
  ) async {
    await show(tester, refused: {'hosts[1]': 'Nothing answers there.'});
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(find.text('2: Nothing answers there.'), findsOneWidget);
    expect(focusIn(_box('hosts')), isTrue);
  });

  testWidgets('the form\'s hint asks for one list alone', (tester) async {
    await show(
      tester,
      textLines: false,
      form: const {
        'fields': {
          'hosts': {'widget': 'lines'},
          'tags': <String, Object?>{},
          'kinds': <String, Object?>{},
        },
      },
    );
    expect(_text(tester, 'hosts'), 'a.example\nb.example');
    expect(find.byKey(const Key('form-add-tags')), findsOneWidget);
  });
}
