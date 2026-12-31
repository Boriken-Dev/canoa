// An added entry writes no default, and shows each one.

import 'package:caney_forms/caney_forms.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'support.dart';

const _row = {
  'type': 'object',
  'properties': {
    'who': {'type': 'string', 'title': 'Who', 'default': 'system'},
    'port': {'type': 'integer', 'title': 'Port', 'default': 443},
    'on': {'type': 'boolean', 'title': 'On', 'default': true},
    'kind': {
      'type': 'string',
      'title': 'Kind',
      'enum': ['a', 'b'],
      'x-enum-labels': {'a': 'Aerial', 'b': 'Network'},
      'default': 'b',
    },
    'retry': {
      'type': 'object',
      'title': 'Retry',
      'properties': {
        'times': {'type': 'integer', 'title': 'Times', 'default': 3},
      },
    },
    'tags': {
      'type': 'array',
      'title': 'Tags',
      'items': {'type': 'string'},
      'default': ['x', 'y'],
    },
  },
};

const _schema = {
  'type': 'object',
  'properties': {
    'rows': {'type': 'array', 'title': 'Rows', 'items': _row},
    'named': {'type': 'object', 'title': 'Named', 'additionalProperties': _row},
  },
};

Finder _field(String path) => find.byKey(Key('form-field-$path'));
Finder _page(String path) => find.byKey(Key('form-page-$path'));

Finder _in(Finder at, String text) =>
    find.descendant(of: at, matching: find.text(text));

Future<void> _press(WidgetTester tester, Finder at) async {
  await tester.ensureVisible(at);
  await tester.tap(at);
  await tester.pumpAndSettle();
}

/// Every control of the entry at [entry] says or stands at its default.
void _showsDefaults(WidgetTester tester, String entry) {
  expect(_in(_field('$entry.who'), 'Default: system'), findsOneWidget);
  expect(_in(_field('$entry.port'), 'Default: 443'), findsOneWidget);
  expect(_in(_field('$entry.kind'), 'Default: Network'), findsOneWidget);
  expect(_in(_field('$entry.retry.times'), 'Default: 3'), findsOneWidget);
  final on = find.descendant(
    of: _field('$entry.on'),
    matching: find.byType(Switch),
  );
  expect(tester.widget<Switch>(on).value, isTrue);
}

void main() {
  testWidgets('an added row and a map\'s entry show their defaults', (
    tester,
  ) async {
    final model = draftOf(_schema);
    await pushPage(tester, (_) => CaneyForm(model: model, fills: true));
    await _press(tester, find.byKey(const Key('form-add-rows')));
    expect(model.value()['rows'], [<String, Object?>{}]);
    _showsDefaults(tester, 'rows[0]');

    await tester.ensureVisible(find.byKey(const Key('form-add-named')));
    await tester.enterText(find.byKey(const Key('form-add-named')), 'one');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect((model.value()['named']! as Map)['one'], <String, Object?>{});
    _showsDefaults(tester, 'named[one]');
  });

  testWidgets('a row that opens pages says the defaults too', (tester) async {
    final model = draftOf(
      _schema,
      form: const {
        'fields': {
          'rows': {'widget': 'pages', 'rowTitle': 'who', 'rowDetail': 'kind'},
          'named': {
            'widget': 'pages',
            'form': {
              'fields': {
                'tags': {'widget': 'pages'},
              },
            },
          },
        },
      },
    );
    await pushPage(tester, (_) => CaneyForm(model: model, fills: true));
    await _press(tester, _page('rows'));
    await _press(tester, find.byKey(const Key('form-add-rows')));
    _showsDefaults(tester, 'rows[0]');
    await _press(tester, find.byTooltip('Back'));
    // Described by what it takes, but not called by a name all would share.
    expect(_in(_page('rows[0]'), model.words.entry('Rows', 1)), findsOneWidget);
    expect(_in(_page('rows[0]'), 'system'), findsNothing);
    expect(_in(_page('rows[0]'), 'Network'), findsOneWidget);

    await _press(tester, find.byTooltip('Back'));
    await _press(tester, _page('named'));
    await tester.enterText(find.byKey(const Key('form-add-named')), 'one');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(_in(_page('named[one].tags'), 'Default: 2 entries'), findsOneWidget);
    expect(model.value()['named'], {'one': <String, Object?>{}});
  });
}
