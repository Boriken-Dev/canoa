// What Canoa has over caney's form: a check under a button of the caller's, the app's words for a member, what the host offers and
// says of one, the entry that gives a secret to a setting, a secret the host holds, a Save that is given both, and the words said
// when guatiao's functions are not there. The form's own controls and words are tested in caney. A test that draws a form needs the
// host library (see fixtures/guatiao_fixture.dart) and is skipped without it.
@Timeout(Duration(minutes: 2))
library;

import 'package:caney/appearance.dart' show AppWordsScope;
import 'package:canoa/desktop/control_client.dart';
import 'package:canoa/forms/draft_form.dart';
import 'package:canoa/forms/form_paths.dart';
import 'package:canoa/forms/guatiao_library.dart';
import 'package:canoa/l10n/app_text.dart';
import 'package:flutter/foundation.dart' show debugDefaultTargetPlatformOverride;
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

FormDraft _draft() {
  final draft = FormDraft();
  addTearDown(draft.dispose);
  return draft;
}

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

  for (final language in ['en', 'es']) {
    testForm('a saved password is requested again under its field in $language', (tester) async {
      final draft = _draft();
      await tester.pumpWidget(_page(DraftForm(draft: draft, schema: _schema), language: language));
      await tester.pumpAndSettle();
      final refused = FieldRefusal.enterAgain({'keyword': 'enterAgain', 'member': 'token', 'setting': 'server'});
      draft.refuse(refused!, AppText(language: language));
      await tester.pumpAndSettle();
      final message = find.textContaining(language == 'es' ? 'Vuelve' : 'Enter');
      expect(message, findsOneWidget);
      expect(tester.widget<Text>(message).data, contains('server'));
      await tester.enterText(find.byKey(const Key('form-field-token')), 'new value');
      await tester.pumpAndSettle();
      expect(message, findsNothing);
    });
  }

  tearDown(() {
    loaderForTest = null;
  });

  testForm('each member has its title, its help and its control', (tester) async {
    final draft = _draft();
    await tester.pumpWidget(_page(DraftForm(draft: draft, schema: _schema)));
    await tester.pumpAndSettle();
    expect(draft.ready, isTrue);
    expect(find.text('Folder (required)'), findsOneWidget);
    expect(find.text('Where the files go.'), findsOneWidget);
    await tester.enterText(find.byKey(const Key('form-field-folder')), 'C:/ana');
    expect(draft.values()['folder'], 'C:/ana');
  });

  testForm('a list of texts in one box is named by its title for a screen reader and the page\'s accessibility tree', (tester) async {
    final handle = tester.ensureSemantics();
    final draft = _draft();
    await tester.pumpWidget(_page(DraftForm(
      draft: draft,
      schema: const {
        'type': 'object',
        'properties': {
          'hosts': {'type': 'array', 'items': {'type': 'string'}, 'title': 'Hosts that go direct'},
        },
      },
    )));
    await tester.pumpAndSettle();
    final box = find.bySemanticsLabel(RegExp('Hosts that go direct'));
    expect(box, findsOneWidget);
    expect(tester.getSemantics(box).flagsCollection.isTextField, isTrue, reason: 'the label is on the box itself');
    await tester.enterText(find.byKey(const Key('form-field-hosts')), ' ana.example \n\nperson.example');
    expect(draft.values()['hosts'], ['ana.example', 'person.example']);
    handle.dispose();
  });

  testForm('a needed member with nothing in it is shown at the member and stops the check', (tester) async {
    final draft = _draft();
    await tester.pumpWidget(_page(DraftForm(draft: draft, schema: _schema)));
    await tester.pumpAndSettle();
    expect(draft.check(), isFalse);
    await tester.pumpAndSettle();
    expect(find.text('This is needed.'), findsOneWidget);
    await tester.enterText(find.byKey(const Key('form-field-folder')), 'C:/ana');
    await tester.pumpAndSettle();
    expect(find.text('This is needed.'), findsNothing, reason: 'a message goes once its member is changed');
    await tester.enterText(find.byKey(const Key('form-field-keep_days')), '0');
    expect(draft.check(), isFalse, reason: 'below the minimum');
    await tester.enterText(find.byKey(const Key('form-field-keep_days')), '7');
    expect(draft.check(), isTrue);
    expect(draft.values(), {'folder': 'C:/ana', 'keep_days': 7});
  });

  testForm('the same thing found wrong again after its member was changed is said again', (tester) async {
    final draft = _draft();
    await tester.pumpWidget(_page(DraftForm(draft: draft, schema: _schema)));
    await tester.pumpAndSettle();
    draft.check();
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('form-field-folder')), 'x');
    await tester.enterText(find.byKey(const Key('form-field-folder')), '');
    await tester.pumpAndSettle();
    expect(find.text('This is needed.'), findsNothing);
    expect(draft.check(), isFalse);
    await tester.pumpAndSettle();
    expect(find.text('This is needed.'), findsOneWidget);
  });

  testForm('the first problem is scrolled into view', (tester) async {
    final draft = _draft();
    final schema = {
      'type': 'object',
      'properties': {
        'last': {'type': 'string', 'title': 'Last', 'x-order': 99},
        for (var i = 0; i < 12; i++) 'm$i': {'type': 'string', 'title': 'M$i', 'x-order': i},
      },
      'required': ['last'],
    };
    await tester.pumpWidget(_page(DraftForm(draft: draft, schema: schema)));
    await tester.pumpAndSettle();
    expect(draft.check(), isFalse);
    await tester.pumpAndSettle();
    final at = tester.getRect(find.text('This is needed.'));
    expect(at.bottom, lessThanOrEqualTo(600));
    expect(at.top, greaterThanOrEqualTo(0));
  });

  testForm('Enter in a one-line box does what the caller\'s button does', (tester) async {
    var entered = 0;
    await tester.pumpWidget(_page(DraftForm(draft: _draft(), schema: _schema, onEnter: () => entered++)));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('form-field-folder')));
    // What the system's text input sends a one-line box for Enter.
    await tester.testTextInput.receiveAction(TextInputAction.done);
    expect(entered, 1);
  });

  testForm('a path has a chooser only where the host reads this computer\'s files', (tester) async {
    const paths = {
      'type': 'object',
      'properties': {
        'read': {'type': 'string', 'title': 'Read', 'format': 'file-path'},
        'folder': {'type': 'string', 'title': 'Folder', 'format': 'folder-path'},
      },
    };
    debugDefaultTargetPlatformOverride = TargetPlatform.windows;
    try {
      await tester.pumpWidget(_page(FormPaths(local: true, child: DraftForm(key: const ValueKey('local'), schema: paths))));
      await tester.pumpAndSettle();
      expect(find.byTooltip('Choose a file'), findsOneWidget);
      expect(find.byTooltip('Choose a folder'), findsOneWidget);
      await tester.pumpWidget(_page(DraftForm(key: const ValueKey('elsewhere'), schema: paths)));
      await tester.pumpAndSettle();
      expect(find.byTooltip('Choose a file'), findsNothing);
      expect(find.byTooltip('Choose a folder'), findsNothing);
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  testForm('what the host offers by a member\'s widget is a pick, with its detail', (tester) async {
    final draft = _draft();
    await tester.pumpWidget(_page(DraftForm(
      draft: draft,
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
    expect(draft.values()['reader'], 'b');
  });

  testForm('a note is said under its member and a refusal is shown as a problem', (tester) async {
    await tester.pumpWidget(_page(DraftForm(
      draft: _draft(),
      schema: _schema,
      values: const {'folder': 'x'},
      notes: const {'folder': SchemaNote('reported by policy'), 'keep_days': SchemaNote('refused by policy', refused: true)},
    )));
    await tester.pumpAndSettle();
    expect(find.textContaining('reported by policy'), findsOneWidget);
    expect(find.text('refused by policy'), findsOneWidget);
  });

  testForm('a member that comes from another secret is chosen, named, and never typed or checked', (tester) async {
    final draft = _draft();
    await tester.pumpWidget(_page(DraftForm(
      draft: draft,
      schema: _schema,
      values: const {'folder': 'x'},
      sourceChoices: const [SecretSourceChoice('vault', 'The vault')],
      sourceNamePrefix: 'ana',
    )));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('form-field-key')), findsNothing);
    expect(draft.check(), isTrue);
    await tester.tap(find.byKey(const Key('form-from-key')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('The vault').last);
    await tester.pumpAndSettle();
    expect(draft.sources['key'], const SecretSource('vault', 'ana_key'));
    await tester.enterText(find.byKey(const Key('form-from-name-key')), 'other');
    expect(draft.given(), {'key': const SecretSource('vault', 'other')});
    expect(draft.values().containsKey('key'), isFalse);
  });

  testForm('a form with its own Save gives what was set and where it comes from, and says why it was not saved', (tester) async {
    final given = <(Map<String, Object?>, Map<String, SecretSource>)>[];
    var refusal = 'The host said no.';
    await tester.pumpWidget(_page(DraftForm(
      schema: _schema,
      values: const {'token': '[redacted]'},
      sources: const {'key': SecretSource('vault', 'ana_key')},
      sourceChoices: const [SecretSourceChoice('vault', 'The vault')],
      saveLabel: 'Keep',
      onSave: (values, from) async {
        given.add((values, from));
        return refusal.isEmpty ? null : refusal;
      },
    )));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, 'Keep'));
    await tester.pumpAndSettle();
    expect(given, isEmpty, reason: 'a needed member holds nothing');
    expect(find.text('This is needed.'), findsOneWidget);
    await tester.enterText(find.byKey(const Key('form-field-folder')), 'C:/ana');
    await tester.tap(find.widgetWithText(FilledButton, 'Keep'));
    await tester.pumpAndSettle();
    expect(given.single.$1, {'folder': 'C:/ana', 'token': '[redacted]'});
    expect(given.single.$2, {'key': const SecretSource('vault', 'ana_key')});
    expect(find.text('The host said no.'), findsOneWidget);
    refusal = '';
    await tester.tap(find.widgetWithText(FilledButton, 'Keep'));
    await tester.pumpAndSettle();
    expect(given, hasLength(2));
    expect(find.text('The host said no.'), findsNothing);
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
    final draft = _draft();
    await tester.pumpWidget(_page(DraftForm(draft: draft, schema: schema, unsetChoice: true)));
    await tester.pumpAndSettle();

    Switch switchAt(String name) => tester.widget<Switch>(find.descendant(of: find.byKey(Key('form-field-$name')), matching: find.byType(Switch)));
    expect(switchAt('redact').value, isFalse);
    expect(switchAt('verify').value, isTrue);
    expect(find.byType(Switch), findsNWidgets(2));
    expect(draft.values(), isEmpty);

    await tester.tap(find.byKey(const Key('form-field-redact')));
    await tester.pumpAndSettle();
    expect(switchAt('redact').value, isTrue);
    expect(draft.values(), {'redact': true});

    await tester.pumpWidget(_page(DraftForm(draft: _draft(), schema: schema, unsetChoice: true, unsetWithDefault: true)));
    await tester.pumpAndSettle();
    expect(find.byType(Switch), findsNothing);
  });

  testWidgets('without guatiao\'s functions the form says so in plain words, and draws once they are found', (tester) async {
    forgetGuatiaoLoading();
    loaderForTest = () async => throw const GuatiaoUnavailable('form.unavailable.web', 'guatiao/guatiao_intake.wasm: not found');
    final draft = _draft();
    await tester.pumpWidget(_page(DraftForm(draft: draft, schema: _schema)));
    expect(find.byKey(const Key('form-loading')), findsOneWidget);
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('form-unavailable')), findsOneWidget);
    expect(find.textContaining('could not load the part that draws these settings'), findsOneWidget);
    expect(find.textContaining('not found'), findsOneWidget);
    expect(draft.ready, isFalse);
    expect(draft.check(), isFalse);

    // The library the fixture gave stays; only the first look failed. Drawing the form needs it.
    if (guatiaoSkip != null) return forgetGuatiaoLoading();
    loaderForTest = () async {};
    final again = _draft();
    await tester.pumpWidget(_page(DraftForm(key: const ValueKey('again'), draft: again, schema: _schema)));
    await tester.pumpAndSettle();
    expect(again.ready, isTrue);
    forgetGuatiaoLoading();
  });
}
