// What the form asks of guatiao's view: words at once, a new entry's page from
// the press, the app's name for an entry, and a hint seen without the focus.

import 'package:caney/appearance.dart';
import 'package:caney_forms/caney_forms.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'support.dart';

const _schema = {
  'type': 'object',
  'properties': {
    'name': {'type': 'string', 'title': 'Name', 'minLength': 3},
    'profiles': {
      'type': 'object',
      'title': 'Profiles',
      'additionalProperties': {
        'type': 'object',
        'properties': {
          'rate': {'type': 'integer', 'title': 'Rate'},
        },
      },
    },
    'sources': {
      'type': 'array',
      'title': 'Sources',
      'items': {
        'type': 'object',
        'properties': {
          'id': {'type': 'string', 'title': 'Id'},
        },
      },
    },
    'hosts': {
      'type': 'array',
      'title': 'Hosts',
      'items': {'type': 'string'},
      'default': ['a', 'b'],
    },
  },
};

const _hints = {
  'fields': {
    'profiles': {'widget': 'pages'},
    'sources': {'widget': 'pages', 'rowTitle': 'id'},
    'hosts': {'widget': 'lines'},
  },
};

Finder _field(String path) => find.byKey(Key('form-field-$path'));
Finder _row(String path) => find.byKey(Key('form-page-$path'));
final _head = find.byKey(const Key('form-page-head'));

Future<void> _press(WidgetTester tester, Finder at) async {
  await tester.ensureVisible(at);
  await tester.tap(at);
  await tester.pumpAndSettle();
}

Future<void> _show(
  WidgetTester tester,
  ValueNotifier<String> language,
  FormModel model, {
  FormSave? onSave,
}) => tester.pumpWidget(
  MaterialApp(
    home: ValueListenableBuilder(
      valueListenable: language,
      builder: (context, language, _) => AppWordsScope(
        words: AppWords(language),
        child: Scaffold(
          body: ListView(
            children: [
              CaneyForm(model: model, onSave: onSave ?? (_) => const {}),
            ],
          ),
        ),
      ),
    ),
  ),
);

void main() {
  testWidgets('a change of language is drawn in its own frame, over what is '
      'typed and focused', (tester) async {
    final model = draftOf(_schema, form: _hints);
    final language = ValueNotifier('en');
    addTearDown(language.dispose);
    await _show(tester, language, model);
    await tester.enterText(_field('name'), 'abcd');
    await tester.pump();
    final typed = tester.widget<EditableText>(
      find.descendant(of: _field('name'), matching: find.byType(EditableText)),
    );
    typed.controller.selection = const TextSelection.collapsed(offset: 2);

    language.value = 'es';
    await tester.pump();
    expect(find.text('Guardar'), findsOneWidget);
    expect(find.text('Valor predeterminado: a, b'), findsOneWidget);
    expect(typed.controller.text, 'abcd');
    expect(typed.controller.selection.baseOffset, 2);
    expect(typed.focusNode.hasFocus, isTrue);
  });

  testWidgets('a save\'s messages are in the language shown', (tester) async {
    final model = draftOf(_schema, form: _hints);
    final language = ValueNotifier('en');
    addTearDown(language.dispose);
    await _show(tester, language, model);
    await tester.enterText(_field('name'), 'a');
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(find.text('Enter at least 3 characters.'), findsOneWidget);
    language.value = 'es';
    await tester.pumpAndSettle();
    await tester.tap(find.text('Guardar'));
    await tester.pumpAndSettle();
    expect(find.text('Escribe al menos 3 caracteres.'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a new entry\'s page comes in the frame of the press', (
    tester,
  ) async {
    final model = draftOf(_schema, form: _hints);
    await pushPage(tester, (_) => CaneyForm(model: model, fills: true));
    await _press(tester, _row('sources'));
    await tester.tap(find.byKey(const Key('form-add-sources')));
    await tester.pump();
    expect(_field('sources[0].id'), findsOneWidget);
    expect(_head, findsOneWidget);
  });

  for (final how in ['Save is pressed', 'the focus goes elsewhere']) {
    testWidgets('a name left in the add box opens no page where $how', (
      tester,
    ) async {
      final model = draftOf(_schema, form: _hints);
      await pushPage(
        tester,
        (_) => CaneyForm(model: model, fills: true, onSave: (_) => null),
      );
      await _press(tester, _row('profiles'));
      await tester.enterText(find.byKey(const Key('form-add-profiles')), 'one');
      await tester.pump();
      if (how == 'Save is pressed') {
        await tester.tap(find.text('Save'));
      } else {
        FocusManager.instance.primaryFocus?.unfocus();
      }
      await tester.pumpAndSettle();
      expect((model.value()['profiles']! as Map).keys, ['one']);
      expect(_row('profiles[one]'), findsOneWidget);
      expect(_field('profiles[one].rate'), findsNothing);
    });
  }

  testWidgets('Enter in the add box opens the new entry\'s page', (
    tester,
  ) async {
    final model = draftOf(_schema, form: _hints);
    await pushPage(tester, (_) => CaneyForm(model: model, fills: true));
    await _press(tester, _row('profiles'));
    await tester.enterText(find.byKey(const Key('form-add-profiles')), 'one');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(_field('profiles[one].rate'), findsOneWidget);
  });

  testWidgets('a row, its buttons and a problem call an entry the same', (
    tester,
  ) async {
    final model = draftOf(
      _schema,
      form: _hints,
      value: {
        'sources': [
          {'id': 'cable'},
          {'id': 'satellite'},
        ],
      },
    );
    await pushPage(
      tester,
      (_) => CaneyForm(
        model: model,
        fills: true,
        problems: const {'sources[1].nothing': 'Is not there'},
      ),
    );
    await _press(tester, _row('sources'));
    expect(find.byTooltip('Move satellite up'), findsOneWidget);
    expect(find.byTooltip('Remove satellite'), findsOneWidget);
    expect(find.textContaining('satellite: '), findsOneWidget);
  });

  testWidgets('a box of lines shows its default without the focus', (
    tester,
  ) async {
    await pushPage(
      tester,
      (_) => CaneyForm(model: draftOf(_schema, form: _hints), fills: true),
    );
    final box = tester.widget<InputDecorator>(
      find.descendant(
        of: _field('hosts'),
        matching: find.byType(InputDecorator),
      ),
    );
    expect(box.decoration.hintText, 'Default: a, b');
    expect(box.decoration.floatingLabelBehavior, FloatingLabelBehavior.always);
  });
}
