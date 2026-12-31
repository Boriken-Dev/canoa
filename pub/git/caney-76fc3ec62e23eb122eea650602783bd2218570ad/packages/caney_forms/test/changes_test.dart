// What counts as a change, and what a refused save keeps showing.

import 'package:caney_forms/caney_forms.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'form_test.dart' show field, openDialog;
import 'support.dart';

const _tags = {
  'type': 'object',
  'properties': {
    'tags': {
      'type': 'array',
      'title': 'Tags',
      'items': {'type': 'string'},
    },
  },
};

const _nested = {
  'type': 'object',
  'properties': {
    'tags': {
      'type': 'array',
      'items': {'type': 'string'},
    },
    'groups': {
      'type': 'array',
      'items': {
        'type': 'object',
        'properties': {
          'n': {'type': 'string'},
        },
      },
    },
    'tls': {
      'type': 'object',
      'properties': {
        'ca': {'type': 'string'},
      },
    },
    'env': {
      'type': 'object',
      'additionalProperties': {'type': 'string'},
    },
  },
};

void main() {
  testWidgets('a change taken back is none', (tester) async {
    final model = draftOf(oneField);
    await openDialog(tester, model, onSave: (_) => const {});
    await tester.enterText(field('name'), 'typed');
    await tester.enterText(field('name'), '');
    await tester.pump();
    await back(tester);
    expect(asking, isFalse);
  });

  testWidgets('what the app redraws is no change', (tester) async {
    final model = draftOf(oneField);
    await openDialog(tester, model, onSave: (_) => const {});
    model.partsChanged();
    await tester.pumpAndSettle();
    await back(tester);
    expect(asking, isFalse);
  });

  testWidgets('asking leaves a half typed entry in its box', (tester) async {
    final model = draftOf(_tags);
    await openDialog(tester, model, onSave: (_) => const {});
    final box = find.byKey(const Key('form-add-tags'));
    await tester.enterText(box, 'half');
    await back(tester);
    expect(asking, isTrue);
    await answer(tester, 'Keep editing');
    expect(model.read('tags'), isNot(contains('half')));
    expect(find.text('half'), findsOneWidget);
  });

  testWidgets('an entry not added yet is guarded out of sight too', (
    tester,
  ) async {
    final model = draftOf(_tags);
    await pushPage(
      tester,
      (_) => ListView(
        children: [
          CaneyForm(model: model, onSave: (_) => const {}),
          const SizedBox(height: 3000),
        ],
      ),
    );
    await tester.enterText(find.byKey(const Key('form-add-tags')), 'half');
    FocusManager.instance.primaryFocus?.unfocus();
    await tester.pumpAndSettle();
    await tester.drag(find.byType(ListView), const Offset(0, -2500));
    await tester.pumpAndSettle();
    await back(tester);
    expect(asking, isTrue);
  });

  testWidgets('a save leaves nothing to ask about', (tester) async {
    final model = draftOf(oneField);
    await pushPage(
      tester,
      (_) => ListView(
        children: [CaneyForm(model: model, onSave: (_) => const {})],
      ),
    );
    await tester.enterText(field('name'), 'typed');
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(model.isChanged, isFalse);
    await back(tester);
    expect(asking, isFalse);
  });

  testWidgets('mending one refusal keeps the other', (tester) async {
    final model = draftOf(otherFields);
    await openDialog(
      tester,
      model,
      onSave: (_) => const {'first': 'Bad one', 'second': 'Bad two'},
    );
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    await tester.enterText(field('first'), 'mended');
    await tester.pumpAndSettle();
    expect(find.text('Bad one'), findsNothing);
    expect(find.text('Bad two'), findsOneWidget);
  });

  for (final path in [
    'tags[7]',
    'tls.ca',
    'env[GONE]',
    'groups[4].n',
    'nonsense..[',
  ]) {
    testWidgets('a refusal at $path is shown once', (tester) async {
      final model = draftOf(
        _nested,
        value: {
          'tags': ['a'],
          'env': {'PATH': 'x'},
          'groups': [
            {'n': 'q'},
          ],
        },
      );
      await openDialog(tester, model, onSave: (_) => {path: 'REFUSED'});
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      expect(
        find.textContaining('REFUSED', skipOffstage: false),
        findsOneWidget,
      );
    });
  }
}
