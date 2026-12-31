// A list whose entries are one or two short fields: a line each, the fields
// named and their help said once above the list.

import 'package:caney/testing.dart';
import 'package:caney_forms/caney_forms.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'support.dart';

const _match = 'A name, a name and all under it, or a pattern matched whole.';
const _use = 'Which key is shown to it: a name from the list, or system.';

const _rule = {
  'type': 'object',
  'required': ['match'],
  'properties': {
    'match': {'type': 'string', 'title': 'Address', 'description': _match},
    'use': {
      'type': 'string',
      'title': 'Key',
      'description': _use,
      'default': 'system',
    },
  },
};

Map<String, Object?> _list(Map<String, Object?> entry) => {
  'type': 'object',
  'properties': {
    'rules': {
      'type': 'array',
      'title': 'Rules',
      'description': 'The first that matches decides.',
      'items': entry,
    },
  },
};

const _two = {
  'rules': [
    {'match': 'a.example'},
    {'match': 'b.example', 'use': 'work'},
  ],
};

Finder _field(String path) => find.byKey(Key('form-field-$path'));

Future<void> _width(WidgetTester tester, double width) async {
  tester.view.devicePixelRatio = 1;
  tester.view.physicalSize = Size(width, 800);
  addTearDown(tester.view.reset);
}

Future<FormModel> _show(
  WidgetTester tester, {
  Map<String, Object?> entry = _rule,
  Map<String, Object?>? form,
  FormSave? onSave,
}) async {
  await tester.pumpWidget(const SizedBox());
  final model = draftOf(_list(entry), form: form, value: _two);
  await pushPage(
    tester,
    (_) => CaneyForm(
      model: model,
      fills: true,
      padding: const EdgeInsets.all(16),
      onSave: onSave ?? (_) => <String, String>{},
    ),
  );
  return model;
}

/// Whether the two fields of the entry at [at] stand on one line.
bool _oneLine(WidgetTester tester, int at) {
  final match = tester.getRect(_field('rules[$at].match'));
  final use = tester.getRect(_field('rules[$at].use'));
  return use.left >= match.right && (use.top - match.top).abs() < 1;
}

/// How many things a screen reader is told as [label] with [help] under it.
int _heard(WidgetTester tester, String label, String help) {
  var found = 0;
  bool visit(SemanticsNode node) {
    final data = node.getSemanticsData();
    // An unset box says its default after its name.
    if (data.label.split('\n').first == label && data.hint.contains(help)) {
      found++;
    }
    node.visitChildren(visit);
    return true;
  }

  visit(
    tester.binding.rootPipelineOwner.semanticsOwner?.rootSemanticsNode ??
        tester.getSemantics(find.byType(Scaffold).last),
  );
  return found;
}

void main() {
  testWidgets('an entry of two short fields stands on one line', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await _width(tester, 1000);
    await _show(tester);
    expect(_oneLine(tester, 0), isTrue);
    expect(_oneLine(tester, 1), isTrue);
    // Named and explained once, above the list.
    for (final said in ['Address (required)', 'Key', _match, _use]) {
      expect(find.text(said), findsOneWidget, reason: said);
    }
    expect(
      tester.getRect(find.text('Key')).left,
      closeTo(tester.getRect(_field('rules[0].use')).left, 1),
    );
    // At each field a screen reader still hears both.
    expect(_heard(tester, 'Key', _use), 2);
    semantics.dispose();
  });

  testWidgets('where the width does not allow it, one is under the other', (
    tester,
  ) async {
    await _width(tester, 360);
    await _show(tester);
    expect(_oneLine(tester, 0), isFalse);
    expect(
      tester.getRect(_field('rules[0].use')).top,
      greaterThan(tester.getRect(_field('rules[0].match')).bottom),
    );
    expect(find.text(_use), findsOneWidget);
    // Each box has its name over it, and the list says it once more.
    expect(find.text('Key'), findsNWidgets(3));
  });

  testWidgets('a problem shows at its own field and has the focus', (
    tester,
  ) async {
    await _width(tester, 1000);
    await _show(tester, onSave: (_) => {'rules[1].use': 'No such key.'});
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    final said = tester.getRect(find.text('No such key.'));
    final at = tester.getRect(_field('rules[1].use'));
    expect(said.left, closeTo(at.left, 16));
    expect(said.top, greaterThanOrEqualTo(at.bottom));
    expect(focusIn(_field('rules[1].use')), isTrue);
  });

  testWidgets('a refusal reaches a line on a page of the form', (tester) async {
    await _width(tester, 1000);
    final model = draftOf(
      {
        'type': 'object',
        'properties': {
          'net': {
            'type': 'object',
            'title': 'Network',
            'properties': _list(_rule)['properties'],
          },
        },
      },
      form: const {
        'fields': {
          'net': {'widget': 'pages'},
        },
      },
      value: {'net': _two},
    );
    await pushPage(
      tester,
      (_) => CaneyForm(
        model: model,
        fills: true,
        onSave: (_) => {'net.rules[1].use': 'No such key.'},
      ),
    );
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(focusIn(_field('net.rules[1].use')), isTrue);
  });

  testWidgets('by arrows every field and button of the lines is reached', (
    tester,
  ) async {
    await _width(tester, 1000);
    final model = draftOf(_list(_rule), value: _two);
    await pushPage(
      tester,
      (_) => CaneyForm(model: model, fills: true, onSave: (_) => {}),
      tv: true,
    );
    final walk = await walkWithArrows((key) async {
      await tester.sendKeyEvent(key);
      await tester.pumpAndSettle();
    });
    expect(walk.missed, isEmpty);
    expect(walk.lost, isEmpty);
    expect(walk.traps, isEmpty);
  });

  testWidgets('what is said of the whole list is said once, and gone to', (
    tester,
  ) async {
    await _width(tester, 1000);
    final model = draftOf(_list(_rule), value: _two);
    await pushPage(
      tester,
      (_) => CaneyForm(
        model: model,
        fills: true,
        notes: const {'rules': 'Kept for this computer.'},
        onSave: (_) => {'rules': 'No rule matches all.'},
      ),
    );
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(find.text('No rule matches all.'), findsOneWidget);
    expect(find.text('Kept for this computer.'), findsOneWidget);
    expect(FocusManager.instance.primaryFocus, isNot(isA<FocusScopeNode>()));
  });

  testWidgets('its buttons move and take out as before', (tester) async {
    await _width(tester, 1000);
    final model = await _show(tester);
    await tester.tap(find.byKey(const Key('form-up-rules-1')));
    await tester.pumpAndSettle();
    expect(model.read('rules[0].match'), 'b.example');
    await tester.tap(find.byKey(const Key('form-remove-rules-0')));
    await tester.pumpAndSettle();
    expect(model.lengthOf('rules'), 1);
    await tester.tap(find.byKey(const Key('form-add-rules')));
    await tester.pumpAndSettle();
    expect(_oneLine(tester, 1), isTrue);
    expect(find.text(_use), findsOneWidget);
  });

  testWidgets('the hint has it or not, and a long entry is no line', (
    tester,
  ) async {
    await _width(tester, 1000);
    const three = {
      'type': 'object',
      'properties': {
        'match': {'type': 'string', 'title': 'Address'},
        'use': {'type': 'string', 'title': 'Key'},
        'on': {'type': 'boolean', 'title': 'On'},
      },
    };
    await _show(tester, entry: three);
    expect(_oneLine(tester, 0), isFalse);
    await _show(
      tester,
      entry: three,
      form: const {
        'fields': {
          'rules': {'oneLine': true},
        },
      },
    );
    expect(_oneLine(tester, 0), isTrue);
    await _show(
      tester,
      form: const {
        'fields': {
          'rules': {'oneLine': false},
        },
      },
    );
    expect(_oneLine(tester, 0), isFalse);
    expect(find.text(_use), findsNWidgets(2));
    // A group inside an entry is never put on a line.
    await _show(
      tester,
      entry: const {
        'type': 'object',
        'properties': {
          'match': {'type': 'string', 'title': 'Address'},
          'use': {
            'type': 'object',
            'properties': {
              'name': {'type': 'string', 'title': 'Name'},
            },
          },
        },
      },
      form: const {
        'fields': {
          'rules': {'oneLine': true},
        },
      },
    );
    expect(
      find.byKey(const Key('form-field-rules[0].use.name')),
      findsOneWidget,
    );
    expect(find.text('Address'), findsNWidgets(2));
  });
}
