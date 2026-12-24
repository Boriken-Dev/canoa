// What a form sends to the host for what a person typed, as a table of shapes the app's forms are made of, each with the value that is
// sent. While the older form is still in the app, both are drawn, given the same typing, and must send that value.
@Timeout(Duration(minutes: 2))
library;

import 'package:canoa/forms/schema_fields.dart';
import 'package:canoa/forms/shared_form.dart';
import 'package:canoa/l10n/app_text.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/guatiao_fixture.dart';

Widget _page(Widget form) => MaterialApp(
  home: AppTextScope(text: AppText(language: 'en'), child: Scaffold(body: SingleChildScrollView(child: form))),
);

typedef _Typing = Future<void> Function(WidgetTester tester);

Future<void> _type(WidgetTester tester, String path, String text) => tester.enterText(find.byKey(Key('form-field-$path')), text);

final class _Case {
  const _Case(this.schema, this.values, this.sent, {this.form = const {}, this.typing});

  final Map<String, Object?> schema, form, values, sent;
  final _Typing? typing;
}

Map<String, Object?> _object(Map<String, Object?> properties, {List<String> required = const []}) => {
  'type': 'object',
  'required': required,
  'properties': properties,
};

final _cases = <String, _Case>{
  // A source added in Settings, a route, an environment, a place for history, a catalog source.
  'text and a list of lines typed': _Case(
    _object({
      'name': {'type': 'string', 'title': 'Name'},
      'program': {'type': 'string', 'title': 'Program'},
      'args': {'type': 'array', 'title': 'Arguments', 'items': {'type': 'string'}},
    }, required: ['name', 'program']),
    const {},
    const {'name': 'Mine', 'program': 'my-agent', 'args': ['--acp', 'a b']},
    typing: (tester) async {
      await _type(tester, 'name', 'Mine');
      await _type(tester, 'program', 'my-agent');
      await _type(tester, 'args', '--acp\n\n  a b  \n');
    },
  ),
  'a text emptied again is not sent': _Case(
    _object({'a': {'type': 'string'}, 'b': {'type': 'string'}}),
    const {'b': 'q'},
    const {'b': 'q'},
    typing: (tester) async {
      await _type(tester, 'a', 'x');
      await _type(tester, 'a', '');
    },
  ),
  'numbers are numbers': _Case(
    _object({'port': {'type': 'integer', 'minimum': 1}, 'ratio': {'type': 'number'}}),
    const {},
    const {'port': 587, 'ratio': 0.5},
    typing: (tester) async {
      await _type(tester, 'port', '587');
      await _type(tester, 'ratio', '0.5');
    },
  ),
  'members nobody declared are not sent': _Case(
    _object({'a': {'type': 'string'}}),
    const {'a': 'x', 'other': 1},
    const {'a': 'x'},
  ),
  'a switch left alone is not sent, one set is': _Case(
    _object({'on': {'type': 'boolean', 'default': true}, 'off': {'type': 'boolean', 'default': true}}),
    const {'off': false},
    const {'off': false},
  ),
  'a choice with a default left alone is not sent': _Case(
    _object({'mode': {'type': 'string', 'enum': ['a', 'b'], 'default': 'b'}}),
    const {},
    const {},
  ),
  'a member hidden by its condition is not sent': _Case(
    _object({'kind': {'type': 'string', 'enum': ['x', 'y']}, 'extra': {'type': 'string'}}),
    const {'kind': 'y', 'extra': 'kept?'},
    const {'kind': 'y'},
    form: const {
      'fields': {'extra': {'visibleWhen': {'field': 'kind', 'equals': 'x'}}},
    },
  ),
  'a secret the host holds is kept as it is': _Case(
    _object({'token': {'type': 'string', 'writeOnly': true}}),
    const {'token': secretPlaceholder},
    const {'token': secretPlaceholder},
  ),
  'a secret the host holds is kept when its box was typed in and emptied': _Case(
    _object({'token': {'type': 'string', 'writeOnly': true}}),
    const {'token': secretPlaceholder},
    const {'token': secretPlaceholder},
    typing: (tester) async {
      await _type(tester, 'token', 'abc');
      await _type(tester, 'token', '');
    },
  ),
  'a secret the host holds is kept when a condition hides it': _Case(
    _object({'kind': {'type': 'string', 'enum': ['x', 'y']}, 'token': {'type': 'string', 'writeOnly': true}}),
    const {'kind': 'y', 'token': secretPlaceholder},
    const {'kind': 'y', 'token': secretPlaceholder},
    form: const {
      'fields': {'token': {'visibleWhen': {'field': 'kind', 'equals': 'x'}}},
    },
  ),
  'a secret the host holds is taken out with its button': _Case(
    _object({'token': {'type': 'string', 'writeOnly': true}, 'a': {'type': 'string'}}),
    const {'token': secretPlaceholder, 'a': 'x'},
    const {'a': 'x'},
    typing: (tester) async {
      await tester.tap(find.byKey(const Key('form-clear-token')));
      await tester.pump();
      await _type(tester, 'token', '');
    },
  ),
  'a secret typed over the one held replaces it': _Case(
    _object({'token': {'type': 'string', 'writeOnly': true}}),
    const {'token': secretPlaceholder},
    const {'token': 'new'},
    typing: (tester) async {
      await _type(tester, 'token', 'new');
    },
  ),
  'the rows of a list keep their order and drop a blank one': _Case(
    _object({
      'rows': {
        'type': 'array',
        'items': _object({'n': {'type': 'string'}, 'k': {'type': 'string', 'default': 'd'}}),
      },
    }),
    const {
      'rows': [
        {'n': 'b', 'k': 'd'},
        {'n': '', 'k': 'd'},
        {'n': 'a', 'k': 'd'},
      ],
    },
    const {
      'rows': [
        {'n': 'b', 'k': 'd'},
        {'n': 'a', 'k': 'd'},
      ],
    },
  ),
  'a number or a text the form starts with and the person does not touch is sent': _Case(
    _object({'n': {'type': 'integer'}, 't': {'type': 'string'}}),
    const {'n': 3, 't': 'x'},
    const {'n': 3, 't': 'x'},
  ),
};

void main() {
  testForm('a caller that keeps all it was given reads everything, members nobody declared included', (tester) async {
    final controller = SharedFormController();
    await tester.pumpWidget(_page(SharedForm(
      controller: controller,
      schema: _object({'a': {'type': 'string'}}),
      values: const {'a': 'x', 'other': 1},
    )));
    await tester.pumpAndSettle();
    expect(controller.everything(), {'a': 'x', 'other': 1});
    expect(controller.values(), {'a': 'x'});
  });

  testForm('a row that leaves out a member with a default is sent with it', (tester) async {
    final controller = SharedFormController();
    await tester.pumpWidget(_page(SharedForm(
      controller: controller,
      schema: _object({
        'rows': {
          'type': 'array',
          'items': _object({'n': {'type': 'string'}, 'k': {'type': 'string', 'default': 'd'}}),
        },
      }),
      values: const {
        'rows': [
          {'n': 'a'},
        ],
      },
    )));
    await tester.pumpAndSettle();
    expect(controller.values(), {
      'rows': [
        {'n': 'a', 'k': 'd'},
      ],
    });
  });

  for (final MapEntry(:key, :value) in _cases.entries) {
    testForm('sent: $key', (tester) async {
      // The older form, given the same typing.
      Map<String, Object?> older = {...value.values};
      await tester.pumpWidget(_page(SchemaFields(key: const ValueKey('older'), schema: value.schema, form: value.form, values: older, onValues: (held) => older = held)));
      await tester.pumpAndSettle();
      await value.typing?.call(tester);
      await tester.pumpAndSettle();
      expect(collectSchemaValues(value.schema, value.form, older), value.sent, reason: 'the older form');

      final controller = SharedFormController();
      await tester.pumpWidget(_page(SharedForm(key: const ValueKey('newer'), controller: controller, schema: value.schema, form: value.form, values: value.values)));
      await tester.pumpAndSettle();
      await value.typing?.call(tester);
      await tester.pumpAndSettle();
      expect(controller.values(), value.sent, reason: 'the form now');
    });
  }
}
