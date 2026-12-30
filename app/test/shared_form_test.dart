// The form the app draws with guatiao's widgets: the settings row each member is in, the app's words in two languages, what the host
// offers and says of a member, the entry that gives a secret to a setting, a secret the host holds, and the words said when guatiao's
// functions are not there. A test that draws a form needs the host library (see fixtures/guatiao_fixture.dart) and is skipped without it.
@Timeout(Duration(minutes: 2))
library;

import 'package:caney/appearance.dart' show AppWordsScope;
import 'package:canoa/desktop/control_client.dart';
import 'package:canoa/forms/form_paths.dart';
import 'package:canoa/forms/form_words.dart';
import 'package:canoa/forms/guatiao_library.dart';
import 'package:canoa/forms/shared_form.dart';
import 'package:canoa/l10n/app_text.dart';
import 'package:canoa/settings/settings_row.dart';
import 'package:flutter/gestures.dart' show PointerDeviceKind;
import 'package:flutter_test/flutter_test.dart';
import 'package:guatiao_flutter/guatiao_flutter.dart';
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
  home: AppWordsScope(
    words: AppText(language: language),
    child: Scaffold(body: SingleChildScrollView(child: form)),
  ),
);

void main() {
  test('a null is not sent, however deep: a setting holds none', () {
    final schema = {
      'type': 'object',
      'properties': {
        'proxy': {'type': 'string'},
        'server': {'type': 'object'},
      },
    };
    final values = {
      'proxy': null,
      'server': {
        'host': 'h',
        'user': null,
        'tags': [
          {'name': 'a', 'note': null},
        ],
      },
    };
    expect(keptValues(schema, values), {
      'server': {
        'host': 'h',
        'tags': [
          {'name': 'a'},
        ],
      },
    });
  });

  test('a saved password is requested again under its field in both languages', () {
    final form = SharedFormController();
    addTearDown(form.dispose);
    for (final language in ['en', 'es']) {
      final refused = FieldRefusal.enterAgain({'keyword': 'enterAgain', 'member': 'token', 'setting': 'server'});
      form.refuse(refused!, AppText(language: language));
      expect(form.problems.keys, ['token']);
      expect(form.problems['token'], contains(language == 'es' ? 'Vuelve' : 'Enter'));
      expect(form.problems['token'], contains('server'));
    }
  });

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

  const paths = {
    'type': 'object',
    'properties': {
      'read': {'type': 'string', 'title': 'Read', 'format': 'file-path'},
      'vault': {'type': 'string', 'title': 'Vault', 'format': 'new-file-path'},
      'folder': {'type': 'string', 'title': 'Folder', 'format': 'folder-path'},
      'name': {'type': 'string', 'title': 'Name'},
    },
  };

  testForm('a path is chosen with the button in its box where the host reads this computer\'s files', (tester) async {
    final controller = SharedFormController();
    final asked = <PathKind>[];
    String? answer = '/home/ana/one';
    await tester.pumpWidget(_page(FormPaths(
      choose: (_, kind) async {
        asked.add(kind);
        return answer;
      },
      child: SharedForm(controller: controller, schema: paths),
    )));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('form-pick-name')), findsNothing);
    for (final (member, tooltip) in [('read', 'Choose a file'), ('vault', 'Choose where to make the file'), ('folder', 'Choose a folder')]) {
      final button = find.byKey(Key('form-pick-$member'));
      expect(tester.widget<IconButton>(button).tooltip, tooltip);
      await tester.tap(button);
      await tester.pumpAndSettle();
      expect(controller.values()[member], '/home/ana/one');
    }
    expect(asked, [PathKind.file, PathKind.newFile, PathKind.folder]);
    // Closing the dialog leaves what is there.
    answer = null;
    await tester.tap(find.byKey(const Key('form-pick-vault')));
    await tester.pumpAndSettle();
    expect(controller.values()['vault'], '/home/ana/one');
  });

  testForm('a page with no dialog for the host\'s files has no button, and the path is typed', (tester) async {
    final controller = SharedFormController();
    await tester.pumpWidget(_page(SharedForm(controller: controller, schema: paths)));
    await tester.pumpAndSettle();
    for (final member in ['read', 'vault', 'folder']) {
      expect(find.byKey(Key('form-pick-$member')), findsNothing);
    }
    await tester.enterText(find.byKey(const Key('form-field-vault')), '/srv/vault.guacara');
    expect(controller.values()['vault'], '/srv/vault.guacara');
    expect(controller.check(), isTrue);
  });

  testForm('a new password is typed twice, in the app\'s words, and is not kept while the two differ', (tester) async {
    for (final (language, again, differ) in [
      ('en', 'Password, once more', 'Type the same in both boxes.'),
      ('es', 'Password, otra vez', 'Escriba lo mismo en las dos casillas.'),
    ]) {
      final controller = SharedFormController();
      await tester.pumpWidget(_page(
        SharedForm(key: ValueKey(language), controller: controller, schema: const {
          'type': 'object',
          'properties': {
            'password': {'type': 'string', 'title': 'Password', 'format': 'new-password', 'writeOnly': true},
          },
        }),
        language: language,
      ));
      await tester.pumpAndSettle();
      await tester.enterText(find.byKey(const Key('form-field-password')), 'one two');
      await tester.enterText(find.byKey(const Key('form-again-password')), 'one');
      await tester.pumpAndSettle();
      expect(find.text(again), findsOneWidget);
      expect(find.text(differ), findsWidgets);
      expect(controller.check(), isFalse);
      await tester.enterText(find.byKey(const Key('form-again-password')), 'one two');
      await tester.pumpAndSettle();
      expect(controller.check(), isTrue);
      expect(controller.values(), {'password': 'one two'});
    }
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
    // The library says which limit was broken: a code of 3 is short, not outside "between 4 and 8".
    expect(controller.problems, {'code': 'At least 4 characters.', 'port': 'At least 1.'});
  });

  testForm('a value is told the one limit it broke, in English and in Spanish', (tester) async {
    const schema = {
      'type': 'object',
      'properties': {
        'code': {'type': 'string', 'title': 'Code', 'minLength': 4, 'maxLength': 8},
        'port': {'type': 'integer', 'title': 'Port', 'minimum': 1},
      },
    };
    for (final (language, code, expected) in [
      ('en', 'ana', {'code': 'At least 4 characters.', 'port': 'At least 1.'}),
      ('en', 'abcdefghi', {'code': 'At most 8 characters.', 'port': 'At least 1.'}),
      ('es', 'ana', {'code': 'Al menos 4 caracteres.', 'port': 'Al menos 1.'}),
      ('es', 'abcdefghi', {'code': 'Como máximo 8 caracteres.', 'port': 'Al menos 1.'}),
    ]) {
      final controller = SharedFormController();
      await tester.pumpWidget(_page(
        SharedForm(key: ValueKey('$language $code'), controller: controller, schema: schema, values: {'code': code, 'port': 0}),
        language: language,
      ));
      await tester.pumpAndSettle();
      expect(controller.check(), isFalse, reason: language);
      expect(controller.problems, expected, reason: '$language $code');
    }
  });

  test('FormWords.invalid names the single broken limit when keyword and limit are given, and keeps all declared limits when null', () {
    final en = CanoaFormWords(AppText(language: 'en'));
    final es = CanoaFormWords(AppText(language: 'es'));
    final boundedCode = FieldSchema(const {'type': 'string', 'minLength': 4, 'maxLength': 8});
    final boundedPort = FieldSchema(const {'type': 'integer', 'minimum': 1, 'maximum': 65535});
    final boundedItems = FieldSchema(const {'type': 'array', 'minItems': 2, 'maxItems': 5});

    expect(
      en.invalid(boundedCode, const FormRefusal(keyword: 'minLength', limit: 4, expected: 'text of between 4 and 8 characters', message: 'too short')),
      'At least 4 characters.',
    );
    expect(
      es.invalid(boundedCode, const FormRefusal(keyword: 'maxLength', limit: 8, expected: 'text of between 4 and 8 characters', message: 'too long')),
      'Como máximo 8 caracteres.',
    );
    expect(
      en.invalid(boundedPort, const FormRefusal(keyword: 'minimum', limit: 1, expected: 'a number between 1 and 65535', message: 'too small')),
      'At least 1.',
    );
    expect(
      es.invalid(boundedPort, const FormRefusal(keyword: 'maximum', limit: 65535, expected: 'a number between 1 and 65535', message: 'too big')),
      'Como máximo 65535.',
    );
    expect(
      en.invalid(boundedItems, const FormRefusal(keyword: 'minItems', limit: 2, expected: 'between 2 and 5 items', message: 'too few')),
      'At least 2 entries.',
    );
    expect(
      es.invalid(boundedItems, const FormRefusal(keyword: 'maxItems', limit: 5, expected: 'between 2 and 5 items', message: 'too many')),
      'Como máximo 5 entradas.',
    );
    expect(
      en.invalid(FieldSchema(const {'type': 'number', 'exclusiveMinimum': 0}), const FormRefusal(keyword: 'exclusiveMinimum', limit: 0, expected: 'greater than 0', message: 'too small')),
      'A number greater than 0.',
    );
    expect(
      es.invalid(FieldSchema(const {'type': 'number', 'exclusiveMaximum': 1}), const FormRefusal(keyword: 'exclusiveMaximum', limit: 1, expected: 'less than 1', message: 'too big')),
      'Un número menor que 1.',
    );
    expect(
      en.invalid(FieldSchema(const {'type': 'integer', 'multipleOf': 5}), const FormRefusal(keyword: 'multipleOf', limit: 5, expected: 'a multiple of 5', message: 'not multiple')),
      'A multiple of 5.',
    );
    expect(
      es.invalid(FieldSchema(const {'type': 'integer', 'multipleOf': 5}), const FormRefusal(keyword: 'multipleOf', limit: 5, expected: 'a multiple of 5', message: 'not multiple')),
      'Un múltiplo de 5.',
    );
    // Today's native library passes null keyword and limit: fall back to all declared limits.
    expect(
      en.invalid(boundedCode, const FormRefusal(expected: 'text of between 4 and 8 characters', message: 'bad')),
      'Between 4 and 8 characters.',
    );
    expect(
      es.invalid(boundedCode, const FormRefusal(expected: 'text of between 4 and 8 characters', message: 'bad')),
      'Entre 4 y 8 caracteres.',
    );
    // A refusal of an entry or member inside the field keeps the library's sentence.
    expect(
      en.invalid(boundedItems, const FormRefusal(keyword: 'minLength', limit: 4, message: 'entry 1 is too short')),
      'entry 1 is too short',
    );
  });

  testForm('backticks in help and note are drawn as code, and stripped in list tooltips', (tester) async {
    const schema = {
      'type': 'object',
      'properties': {
        'tool': {'type': 'string', 'title': 'Tool', 'description': 'Use `bw` or `op`.'},
        'rules': {
          'type': 'array',
          'title': 'Rules',
          'items': {
            'type': 'object',
            'properties': {
              'host': {'type': 'string', 'title': 'Host', 'description': 'Read `docs`.'},
            },
          },
        },
      },
    };
    await tester.pumpWidget(_page(SharedForm(
      controller: SharedFormController(),
      schema: schema,
      values: const {'rules': [{'host': 'ana.example'}]},
      notes: const {'tool': SchemaNote('Set by `policy`.')},
    )));
    await tester.pumpAndSettle();
    expect(find.text('Use `bw` or `op`.'), findsNothing);
    expect(find.text('Set by `policy`.'), findsNothing);
    final helpProse = tester.widget<FormProse>(find.byWidgetPredicate((w) => w is FormProse && w.text == 'Use `bw` or `op`.'));
    expect(FormProse.plain(helpProse.text), 'Use bw or op.');
    final noteProse = tester.widget<FormProse>(find.byKey(const Key('form-said-tool')));
    expect(noteProse.text, 'Set by `policy`.');
    expect(find.byWidgetPredicate((widget) => widget is Tooltip && widget.message == 'Read docs.'), findsOneWidget);
  });

  testForm('under unsetChoice, a defaulted flag is a switch unless unsetWithDefault is set', (tester) async {
    const schema = {
      'type': 'object',
      'properties': {
        'redact': {'type': 'boolean', 'title': 'Redact', 'default': false},
        'verify': {'type': 'boolean', 'title': 'Verify', 'default': true},
        'plain': {'type': 'boolean', 'title': 'Plain'},
      },
    };
    final controller = SharedFormController();
    await tester.pumpWidget(_page(SharedForm(controller: controller, schema: schema, unsetChoice: true)));
    await tester.pumpAndSettle();

    Switch switchAt(String name) => tester.widget<Switch>(find.descendant(of: find.byKey(Key('form-field-$name')), matching: find.byType(Switch)));
    expect(switchAt('redact').value, isFalse);
    expect(switchAt('verify').value, isTrue);
    expect(tester.widget(find.byKey(const Key('form-field-plain'))), isA<DropdownButtonFormField<int>>());
    expect(controller.values(), isEmpty);

    await tester.tap(find.descendant(of: find.byKey(const Key('form-field-redact')), matching: find.byType(Switch)));
    await tester.pumpAndSettle();
    expect(switchAt('redact').value, isTrue);
    expect(controller.values(), {'redact': true});

    final layered = SharedFormController();
    await tester.pumpWidget(_page(SharedForm(controller: layered, schema: schema, unsetChoice: true, unsetWithDefault: true)));
    await tester.pumpAndSettle();
    expect(tester.widget(find.byKey(const Key('form-field-redact'))), isA<DropdownButtonFormField<int>>());
    expect(find.byType(Switch), findsNothing);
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
