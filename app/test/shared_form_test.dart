// The form the app draws with guatiao's widgets: the settings row each member is in, the app's words in two languages, what the host
// offers and says of a member, the entry that gives a secret to a setting, a secret the host holds, and the words said when guatiao's
// functions are not there. A test that draws a form needs the host library (see fixtures/guatiao_fixture.dart) and is skipped without it.
@Timeout(Duration(minutes: 2))
library;

import 'package:canoa/forms/guatiao_library.dart';
import 'package:canoa/forms/shared_form.dart';
import 'package:canoa/l10n/app_text.dart';
import 'package:canoa/settings/settings_row.dart';
import 'package:flutter/gestures.dart' show PointerDeviceKind;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/guatiao_fixture.dart';

const _schema = {
  'type': 'object',
  'required': ['folder', 'key'],
  'properties': {
    'folder': {'type': 'string', 'title': 'Folder', 'description': 'Where the files go.'},
    'keep_days': {'type': ['integer', 'null'], 'title': 'Keep days', 'minimum': 1},
    'token': {'type': 'string', 'title': 'Token', 'writeOnly': true},
    'verbose': {'type': ['boolean', 'null'], 'title': 'Verbose'},
    'reader': {'type': 'string', 'title': 'Reader'},
    'key': {'type': 'string', 'title': 'Key', 'x-from-secret': true},
  },
};

const _form = {
  'fields': {
    'reader': {'widget': 'usage-reader'},
  },
};

Widget _page(Widget form, {String language = 'en'}) => MaterialApp(
  home: AppTextScope(
    text: AppText(language: language),
    child: Scaffold(body: SingleChildScrollView(child: form)),
  ),
);

void main() {
  tearDown(() {
    loaderForTest = null;
  });

  testForm('each member is a settings row with its title, its help and its control', (tester) async {
    final controller = SharedFormController();
    await tester.pumpWidget(_page(SharedForm(controller: controller, schema: _schema)));
    await tester.pumpAndSettle();
    expect(controller.ready, isTrue);
    expect(find.byType(SettingsRow), findsWidgets);
    final row = tester.widget<SettingsRow>(find.ancestor(of: find.byKey(const Key('form-field-folder')), matching: find.byType(SettingsRow)).first);
    expect(row.title, 'Folder');
    expect(row.description, 'Where the files go.');
    await tester.enterText(find.byKey(const Key('form-field-folder')), 'C:/ana');
    expect(controller.values()['folder'], 'C:/ana');
  });

  testForm('a list of texts in one box is named by its title for a screen reader and the page\'s accessibility tree', (tester) async {
    final handle = tester.ensureSemantics();
    final controller = SharedFormController();
    await tester.pumpWidget(_page(SharedForm(
      controller: controller,
      schema: const {
        'type': 'object',
        'properties': {
          'hosts': {'type': 'array', 'items': {'type': 'string'}, 'title': 'Hosts that go direct'},
        },
      },
    )));
    await tester.pumpAndSettle();
    expect(find.bySemanticsLabel('Hosts that go direct'), findsOneWidget);
    expect(tester.getSemantics(find.bySemanticsLabel('Hosts that go direct')).flagsCollection.isTextField, isTrue, reason: 'the label is on the box itself');
    handle.dispose();
  });

  testForm('a needed member with nothing in it is shown at the member and stops the check', (tester) async {
    final controller = SharedFormController();
    await tester.pumpWidget(_page(SharedForm(controller: controller, schema: _schema)));
    await tester.pumpAndSettle();
    expect(controller.check(), isFalse);
    await tester.pumpAndSettle();
    expect(controller.problems.keys, contains('folder'));
    expect(find.byKey(const Key('form-problem-folder')), findsOneWidget);
    await tester.enterText(find.byKey(const Key('form-field-folder')), 'C:/ana');
    await tester.enterText(find.byKey(const Key('form-field-keep_days')), '0');
    expect(controller.check(), isFalse, reason: 'below the minimum');
    await tester.enterText(find.byKey(const Key('form-field-keep_days')), '7');
    expect(controller.check(), isTrue);
    expect(controller.values(), {'folder': 'C:/ana', 'keep_days': 7});
  });

  testForm('the words are the app\'s, in English and in Spanish', (tester) async {
    for (final (language, held, notSet) in [('en', 'Set. Type to replace', 'Not set'), ('es', 'Definido. Escriba para reemplazarlo', 'Sin definir')]) {
      final controller = SharedFormController();
      await tester.pumpWidget(_page(
        SharedForm(key: ValueKey(language), controller: controller, schema: _schema, values: const {'folder': 'x', 'token': '[redacted]'}, unsetChoice: true),
        language: language,
      ));
      await tester.pumpAndSettle();
      expect(find.text(held), findsOneWidget, reason: language);
      expect(find.text(notSet), findsWidgets, reason: language);
    }
  });

  testForm('a secret the host holds is kept as it is, and a clear button takes it out', (tester) async {
    final controller = SharedFormController();
    await tester.pumpWidget(_page(SharedForm(controller: controller, schema: _schema, values: const {'folder': 'x', 'token': '[redacted]'})));
    await tester.pumpAndSettle();
    expect(controller.check(), isTrue, reason: 'held, not checked');
    expect(controller.values()['token'], '[redacted]');
    await tester.tap(find.byKey(const Key('form-clear-token')));
    await tester.pumpAndSettle();
    expect(controller.values().containsKey('token'), isFalse);
  });

  testForm('what the host offers by a member\'s widget is a pick, with its detail', (tester) async {
    final controller = SharedFormController();
    await tester.pumpWidget(_page(SharedForm(
      controller: controller,
      schema: _schema,
      form: _form,
      values: const {'folder': 'x'},
      choices: const {
        'usage-reader': [SchemaChoice(value: 'a', label: 'Reader A', detail: 'the first'), SchemaChoice(value: 'b', label: 'Reader B')],
      },
    )));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('form-field-reader')));
    await tester.pumpAndSettle();
    expect(find.text('Reader A'), findsWidgets);
    expect(find.text('the first'), findsOneWidget);
    await tester.tap(find.text('Reader B').last);
    await tester.pumpAndSettle();
    expect(controller.values()['reader'], 'b');
  });

  testForm('a note is said under its member and a refusal is shown as a problem', (tester) async {
    final controller = SharedFormController();
    await tester.pumpWidget(_page(SharedForm(
      controller: controller,
      schema: _schema,
      values: const {'folder': 'x'},
      notes: const {'folder': SchemaNote('reported by policy'), 'keep_days': SchemaNote('refused by policy', refused: true)},
    )));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('form-said-folder')), findsOneWidget);
    expect(find.text('reported by policy'), findsOneWidget);
    expect(find.byKey(const Key('form-problem-keep_days')), findsOneWidget);
    expect(find.text('refused by policy'), findsOneWidget);
  });

  testForm('a member that comes from another secret is chosen, named, and never typed or checked', (tester) async {
    final controller = SharedFormController();
    final told = <(String, SecretSource?)>[];
    await tester.pumpWidget(_page(SharedForm(
      controller: controller,
      schema: _schema,
      values: const {'folder': 'x'},
      sourceChoices: const [SecretSourceChoice('vault', 'The vault')],
      sourceNamePrefix: 'ana',
      onSource: (key, source) => told.add((key, source)),
    )));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('form-field-key')), findsNothing);
    expect(controller.check(), isTrue);
    await tester.tap(find.byKey(const Key('form-from-key')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('The vault').last);
    await tester.pumpAndSettle();
    expect(told.single, ('key', const SecretSource('vault', 'ana_key')));
    expect(controller.sources['key'], const SecretSource('vault', 'ana_key'));
    await tester.enterText(find.byKey(const Key('form-from-name-key')), 'other');
    expect(told.last.$2, const SecretSource('vault', 'other'));
    expect(controller.values().containsKey('key'), isFalse);
  });

  testForm('the first problem is scrolled into view', (tester) async {
    final controller = SharedFormController();
    final schema = {
      'type': 'object',
      'properties': {
        'last': {'type': 'string', 'title': 'Last', 'x-order': 99},
        for (var i = 0; i < 12; i++) 'm$i': {'type': 'string', 'title': 'M$i', 'x-order': i},
      },
      'required': ['last'],
    };
    await tester.pumpWidget(_page(SharedForm(controller: controller, schema: schema)));
    await tester.pumpAndSettle();
    expect(controller.check(), isFalse);
    await tester.pumpAndSettle();
    final at = tester.getRect(find.byKey(const Key('form-problem-last')));
    expect(at.bottom, lessThanOrEqualTo(600));
    expect(at.top, greaterThanOrEqualTo(0));
  });

  testForm('a value outside its limits is told the limits', (tester) async {
    final controller = SharedFormController();
    const schema = {
      'type': 'object',
      'properties': {
        'code': {'type': 'string', 'title': 'Code', 'minLength': 4, 'maxLength': 8},
        'port': {'type': 'integer', 'title': 'Port', 'minimum': 1},
      },
    };
    await tester.pumpWidget(_page(SharedForm(controller: controller, schema: schema, values: const {'code': 'ana', 'port': 0})));
    await tester.pumpAndSettle();
    expect(controller.check(), isFalse);
    expect(controller.problems, {'code': 'Between 4 and 8 characters.', 'port': 'A number of at least 1.'});
  });

  testForm('a member of an entry of a list is one short row, its help shown when it is pointed at', (tester) async {
    const schema = {
      'type': 'object',
      'properties': {
        'rules': {
          'type': 'array',
          'title': 'Rules',
          'items': {
            'type': 'object',
            'properties': {
              'host': {'type': 'string', 'title': 'Host', 'description': 'A long account of what a host may be.'},
            },
          },
        },
      },
    };
    await tester.pumpWidget(_page(SharedForm(controller: SharedFormController(), schema: schema, values: const {
      'rules': [
        {'host': 'ana.example'},
        {'host': 'person.example'},
      ],
    })));
    await tester.pumpAndSettle();
    expect(find.text('A long account of what a host may be.'), findsNothing);
    expect(find.byWidgetPredicate((widget) => widget is Tooltip && widget.message == 'A long account of what a host may be.'), findsNWidgets(2));
    // Pointed at, it is a column of a readable width and not a line as wide as the window.
    final pointer = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await pointer.addPointer(location: Offset.zero);
    addTearDown(pointer.removePointer);
    await pointer.moveTo(tester.getCenter(find.byKey(const Key('form-field-rules[0].host'))));
    await tester.pump(const Duration(seconds: 1));
    final shown = find.text('A long account of what a host may be.');
    expect(shown, findsOneWidget);
    expect(tester.getSize(find.ancestor(of: shown, matching: find.byType(ConstrainedBox)).first).width, lessThanOrEqualTo(420));
  });

  testWidgets('without guatiao\'s functions the form says so in plain words, and draws once they are found', (tester) async {
    forgetGuatiaoLoading();
    loaderForTest = () async => throw const GuatiaoUnavailable('form.unavailable.web', 'guatiao/guatiao_intake.wasm: not found');
    final controller = SharedFormController();
    await tester.pumpWidget(_page(SharedForm(controller: controller, schema: _schema)));
    expect(find.byKey(const Key('form-loading')), findsOneWidget);
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('form-unavailable')), findsOneWidget);
    expect(find.textContaining('could not load the part that draws these settings'), findsOneWidget);
    expect(find.textContaining('not found'), findsOneWidget);
    expect(controller.ready, isFalse);
    expect(controller.check(), isFalse);

    // The library the fixture gave stays; only the first look failed. Drawing the form needs it.
    if (guatiaoSkip != null) return forgetGuatiaoLoading();
    loaderForTest = () async {};
    final again = SharedFormController();
    await tester.pumpWidget(_page(SharedForm(key: const ValueKey('again'), controller: again, schema: _schema)));
    await tester.pumpAndSettle();
    expect(again.ready, isTrue);
    forgetGuatiaoLoading();
  });
}
