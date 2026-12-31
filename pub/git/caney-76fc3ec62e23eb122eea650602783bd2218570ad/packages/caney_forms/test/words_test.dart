// The language a form speaks.

import 'package:caney/appearance.dart';
import 'package:caney_forms/caney_forms.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'form_test.dart' show field;
import 'support.dart';

Future<void> _show(WidgetTester tester, AppWords words, FormModel model) =>
    tester.pumpWidget(
      MaterialApp(
        home: AppWordsScope(
          words: words,
          child: Scaffold(
            body: ListView(
              children: [CaneyForm(model: model, onSave: (_) => const {})],
            ),
          ),
        ),
      ),
    );

void main() {
  testWidgets('a form is first seen in the person\'s language', (tester) async {
    final model = draftOf({
      ...oneField,
      'required': const ['name'],
    });
    await _show(tester, AppWords('es'), model);
    bool seen() => Visibility.of(tester.element(field('name')));
    expect(seen(), isFalse);
    await tester.pump();
    expect(seen(), isTrue);
    expect(find.textContaining('(required)'), findsNothing);
    expect(find.textContaining('(obligatorio)'), findsOneWidget);
  });

  for (final (language, save, one, many) in [
    (
      'en',
      'Save',
      'Enter at most 1 character.',
      'Enter at least 3 characters.',
    ),
    (
      'es',
      'Guardar',
      'Escribe como máximo 1 carácter.',
      'Escribe al menos 3 caracteres.',
    ),
  ]) {
    testWidgets('one and many in $language', (tester) async {
      final model = draftOf(const {
        'type': 'object',
        'properties': {
          'name': {'type': 'string', 'maxLength': 1},
          'code': {'type': 'string', 'minLength': 3},
        },
      });
      await _show(tester, AppWords(language), model);
      await tester.pumpAndSettle();
      await tester.enterText(field('name'), 'ab');
      await tester.enterText(field('code'), 'ab');
      await tester.tap(find.text(save));
      await tester.pumpAndSettle();
      expect(find.text(one), findsOneWidget);
      expect(find.text(many), findsOneWidget);
    });
  }

  testWidgets('the app\'s own words replace the form\'s', (tester) async {
    final model = draftOf(const {
      'type': 'object',
      'properties': {
        'name': {'type': 'integer', 'maximum': 5},
      },
    });
    await _show(
      tester,
      AppWords(
        'en',
        app: const WordPack(
          strings: {
            'en': {'form.maximum': 'No more than {limit}.'},
          },
        ),
      ),
      model,
    );
    await tester.pumpAndSettle();
    await tester.enterText(field('name'), '9');
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(find.text('No more than 5.'), findsOneWidget);
  });

  testWidgets('a refused pattern is not shown, an example is', (tester) async {
    final model = draftOf(const {
      'type': 'object',
      'properties': {
        'code': {'type': 'string', 'pattern': r'^\d+$'},
        'path': {
          'type': 'string',
          'pattern': '^/',
          'examples': ['/dev/dvb'],
        },
      },
    });
    const refusal = FormRefusal(keyword: 'pattern', limit: '^', message: '^');
    await _show(tester, AppWords('es'), model);
    await tester.pumpAndSettle();
    String said(String path) =>
        model.words.invalid(model.field(path)!, refusal);
    expect(said('code'), 'No tiene el formato esperado.');
    expect(said('path'), 'No tiene el formato esperado. Ejemplo: /dev/dvb');
  });

  testWidgets('a third language has its own form.invalid', (tester) async {
    final model = draftOf(const {
      'type': 'object',
      'properties': {
        'name': {'type': 'string', 'pattern': '^a'},
      },
    });
    const refusal = FormRefusal(keyword: 'pattern', message: 'Its own words');
    await _show(
      tester,
      AppWords(
        'fr',
        app: const WordPack(
          strings: {
            'fr': {'form.invalid': 'Valeur refusée.'},
          },
        ),
      ),
      model,
    );
    await tester.pumpAndSettle();
    expect(
      model.words.invalid(model.field('name')!, refusal),
      'Valeur refusée.',
    );
    // A language nobody wrote the line in hears the schema's refusal.
    const other = FormRefusal(keyword: 'multipleOf', message: 'Its own words');
    await _show(tester, AppWords('de'), model);
    await tester.pumpAndSettle();
    expect(
      model.words.invalid(model.field('name')!, other),
      const FormWords().invalid(model.field('name')!, other),
    );
  });
}
