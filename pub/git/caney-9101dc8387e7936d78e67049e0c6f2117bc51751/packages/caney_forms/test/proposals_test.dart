// The paths an app proposes for a form's path fields.

import 'package:caney/testing.dart';
import 'package:caney_forms/caney_forms.dart';
import 'package:file_selector_platform_interface/file_selector_platform_interface.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'form_test.dart' show field;
import 'support.dart';

const _vault = {
  'type': 'object',
  'required': ['file'],
  'properties': {
    'name': {'type': 'string', 'title': 'Name'},
    'file': {'type': 'string', 'format': 'new-file-path', 'title': 'File'},
    'copy': {'type': 'string', 'format': 'file-path', 'title': 'Copy'},
  },
};

/// `/v/<name>.vault`, `passwords` until there is a name.
String? _byName(String path, Map<String, Object?> draft) {
  if (path != 'file') return null;
  final name = draft['name'] as String?;
  return '/v/${name == null || name.isEmpty ? 'passwords' : name}.vault';
}

/// A computer whose choosers give no path, as a phone's and a browser's.
void _noChoosers() {
  final files = TestDesktopFiles(pickersGivePaths: false);
  addTearDown(files.dispose);
}

Future<void> _show(WidgetTester tester, Widget form) async {
  await pushPage(tester, (_) => ListView(children: [form]));
}

Finder _button(String path) => find.byKey(Key('form-pick-$path'));

/// Takes the focus off whatever has it, and lets the form look again.
Future<void> _unfocus(WidgetTester tester) async {
  FocusManager.instance.primaryFocus?.unfocus();
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('a new form begins with the proposal, which is no change', (
    tester,
  ) async {
    final model = draftOf(_vault);
    await _show(
      tester,
      CaneyForm(
        model: model,
        proposePath: (path, draft) => '/v/$path',
        onSave: (_) => const {},
      ),
    );
    expect(model.read('file'), '/v/file');
    expect(model.holds('copy'), isFalse, reason: 'not required');
    expect(model.isChanged, isFalse);
    await back(tester);
    expect(asking, isFalse);
    expect(find.text('Go'), findsOneWidget);
  });

  testWidgets('a proposal reaches a field in a group', (tester) async {
    final model = draftOf(const {
      'type': 'object',
      'properties': {
        'store': {
          'type': 'object',
          'required': ['file'],
          'properties': {
            'file': {'type': 'string', 'format': 'file-path'},
          },
        },
      },
    });
    await _show(
      tester,
      CaneyForm(model: model, proposePath: (path, draft) => '/v/a'),
    );
    expect(model.read('store.file'), '/v/a');
    expect(model.isChanged, isFalse);
  });

  testWidgets('it follows the draft until the person writes their own', (
    tester,
  ) async {
    final model = draftOf(_vault);
    final shown = ValueNotifier(true);
    addTearDown(shown.dispose);
    await _show(
      tester,
      ValueListenableBuilder(
        valueListenable: shown,
        builder: (context, on, _) => on
            ? CaneyForm(model: model, proposePath: _byName)
            : const SizedBox.shrink(),
      ),
    );
    expect(model.read('file'), '/v/passwords.vault');
    await tester.enterText(field('name'), 'home');
    await tester.pumpAndSettle();
    expect(model.read('file'), '/v/home.vault');

    // A form built again goes on following.
    shown.value = false;
    await tester.pumpAndSettle();
    shown.value = true;
    await tester.pumpAndSettle();
    await tester.enterText(field('name'), 'work');
    await tester.pumpAndSettle();
    expect(model.read('file'), '/v/work.vault');

    await tester.enterText(field('file'), '/mine');
    await tester.enterText(field('name'), 'play');
    await tester.pumpAndSettle();
    await _unfocus(tester);
    expect(model.read('file'), '/mine');
  });

  testWidgets('it does not write under the field that has the focus', (
    tester,
  ) async {
    final model = draftOf(_vault);
    await _show(tester, CaneyForm(model: model, proposePath: _byName));
    await tester.tap(field('file'));
    await tester.pumpAndSettle();
    model.setValue('name', 'home');
    await tester.pumpAndSettle();
    expect(model.read('file'), '/v/passwords.vault');
    await _unfocus(tester);
    expect(model.read('file'), '/v/home.vault');
  });

  testWidgets('what stands outside the form is asked about when it tells', (
    tester,
  ) async {
    final files = <Object?>[];
    for (final name in ['home', 'work']) {
      final outside = TextEditingController();
      addTearDown(outside.dispose);
      final model = draftOf(_vault);
      await _show(
        tester,
        Column(
          children: [
            TextField(key: const Key('outside'), controller: outside),
            CaneyForm(
              model: model,
              proposePath: (path, draft) =>
                  outside.text.isEmpty ? null : '/v/${outside.text}.vault',
              proposeAgain: outside,
              onSave: (_) => const {},
            ),
          ],
        ),
      );
      await tester.enterText(find.byKey(const Key('outside')), name);
      await tester.pumpAndSettle();
      files.add(model.read('file'));
      await back(tester);
    }
    expect(files, ['/v/home.vault', '/v/work.vault']);
  });

  testWidgets('it may tell while a build runs, and its listener moves', (
    tester,
  ) async {
    final first = _Told(), second = _Told();
    final given = ValueNotifier(first);
    addTearDown(given.dispose);
    var proposal = '/v/a';
    final model = draftOf(_vault);
    await _show(
      tester,
      ValueListenableBuilder(
        valueListenable: given,
        builder: (context, again, _) => Column(
          children: [
            Builder(
              builder: (context) {
                if (identical(again, second)) second.tell();
                return const SizedBox.shrink();
              },
            ),
            CaneyForm(
              model: model,
              proposePath: (path, draft) => proposal,
              proposeAgain: again,
            ),
          ],
        ),
      ),
    );
    expect(first.listeners, 1);
    proposal = '/v/b';
    first.tell();
    await tester.pumpAndSettle();
    expect(model.read('file'), '/v/b');
    proposal = '/v/c';
    given.value = second;
    await tester.pumpAndSettle();
    expect((first.listeners, second.listeners), (0, 1));
    expect(model.read('file'), '/v/c');
    expect(tester.takeException(), isNull);
    await back(tester);
    expect(second.listeners, 0);
  });

  testWidgets('what was saved no longer follows', (tester) async {
    final model = draftOf(_vault);
    await _show(
      tester,
      CaneyForm(model: model, proposePath: _byName, onSave: (_) => const {}),
    );
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    await tester.enterText(field('name'), 'renamed');
    await tester.pumpAndSettle();
    expect(model.read('file'), '/v/passwords.vault');
  });

  testWidgets('an entry that has its path is offered one by the button', (
    tester,
  ) async {
    _noChoosers();
    final model = draftOf(_vault, value: {'file': '/old'});
    await _show(tester, CaneyForm(model: model, proposePath: _byName));
    await tester.enterText(field('name'), 'home');
    await tester.pumpAndSettle();
    expect(model.read('file'), '/old');
    await tester.tap(_button('file'));
    await tester.pumpAndSettle();
    expect(model.read('file'), '/v/home.vault');
    // Taken again, it is followed again.
    await tester.enterText(field('name'), 'work');
    await tester.pumpAndSettle();
    await _unfocus(tester);
    expect(model.read('file'), '/v/work.vault');
  });

  testWidgets('the button puts the proposal back over a typed path', (
    tester,
  ) async {
    _noChoosers();
    final model = draftOf(_vault);
    await _show(tester, CaneyForm(model: model, proposePath: _byName));
    await tester.enterText(field('file'), '/mine');
    await tester.pumpAndSettle();
    await tester.tap(_button('file'));
    await tester.pumpAndSettle();
    expect(model.read('file'), '/v/passwords.vault');
  });

  testWidgets('with several folders one is asked for, with one none', (
    tester,
  ) async {
    _noChoosers();
    for (final folders in [
      ['/a', '/b'],
      [r'C:\only'],
    ]) {
      final model = draftOf(_vault, value: {'file': '/old'});
      await _show(
        tester,
        CaneyForm(model: model, proposePath: _byName, folders: folders),
      );
      await tester.tap(_button('file'));
      await tester.pumpAndSettle();
      if (folders.length > 1) {
        await tester.tap(find.text('/b'));
        await tester.pumpAndSettle();
        expect(model.read('file'), '/b/passwords.vault');
      } else {
        expect(model.read('file'), r'C:\only\passwords.vault');
      }
      await back(tester);
    }
  });

  testWidgets('a path with nothing to offer says to type it', (tester) async {
    _noChoosers();
    final model = draftOf(const {
      'type': 'object',
      'properties': {
        'file': {'type': 'string', 'format': 'file-path'},
        'output': {'type': 'string', 'format': 'new-file-path'},
        'folder': {'type': 'string', 'format': 'folder-path'},
      },
    });
    await pushPage(
      tester,
      language: 'es',
      (_) => ListView(children: [CaneyForm(model: model)]),
    );
    expect(find.text('Escribe la ruta.'), findsNWidgets(3));
    expect(find.byType(IconButton), findsNothing);
  });

  testWidgets('a new file is asked for as one there or one to make', (
    tester,
  ) async {
    final before = FileSelectorPlatform.instance;
    final chooser = _Chooser();
    FileSelectorPlatform.instance = chooser;
    addTearDown(() => FileSelectorPlatform.instance = before);
    final model = draftOf(_vault);
    await _show(tester, CaneyForm(model: model, proposePath: _byName));
    for (final (answer, path) in [
      ('A new file', '/made'),
      ('It is there', '/there'),
    ]) {
      await tester.tap(_button('file'));
      await tester.pumpAndSettle();
      await tester.tap(find.text(answer));
      await tester.pumpAndSettle();
      expect(model.read('file'), path);
    }
    expect(chooser.suggested, 'passwords.vault');
  });

  testWidgets('a remote saves a new form without typing a path', (
    tester,
  ) async {
    _noChoosers();
    final model = draftOf(_vault);
    Object? saved;
    await pushPage(
      tester,
      tv: true,
      (_) => ListView(
        children: [
          CaneyForm(
            model: model,
            proposePath: _byName,
            onSave: (draft) {
              saved = draft.read('file');
              return const {};
            },
          ),
        ],
      ),
    );
    final save = find.widgetWithText(FilledButton, 'Save');
    bool onSave() {
      final at = FocusManager.instance.primaryFocus?.context;
      return at != null &&
          find
              .descendant(
                of: save,
                matching: find.byElementPredicate((e) => e == at),
              )
              .evaluate()
              .isNotEmpty;
    }

    for (var i = 0; i < 8 && !onSave(); i++) {
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await tester.pumpAndSettle();
    }
    await tester.sendKeyEvent(LogicalKeyboardKey.select);
    await tester.pumpAndSettle();
    expect(saved, '/v/passwords.vault');
  });

  testWidgets('a path the person cleared stays cleared', (tester) async {
    for (final value in [
      {'file': '/old'},
      null,
    ]) {
      final model = draftOf(_vault, value: value);
      await _show(
        tester,
        CaneyForm(model: model, proposePath: _byName, onSave: (_) => const {}),
      );
      // A new one is saved first: what was saved follows no more.
      if (value == null) {
        await tester.tap(find.text('Save'));
        await tester.pumpAndSettle();
      }
      await tester.enterText(field('file'), '');
      await tester.pumpAndSettle();
      await _unfocus(tester);
      expect(model.text('file') ?? '', '');
      await back(tester);
      await answer(tester, 'Discard');
    }
  });

  testWidgets('a save brings a path out of sight up to date', (tester) async {
    const schema = {
      'type': 'object',
      'properties': {
        'name': {'type': 'string', 'title': 'Name'},
        'store': {
          'type': 'object',
          'title': 'Store',
          'required': ['file'],
          'properties': {
            'file': {'type': 'string', 'format': 'new-file-path'},
          },
        },
      },
    };
    final model = draftOf(
      schema,
      form: const {
        'fields': {
          'store': {'widget': 'dialog'},
        },
      },
    );
    Object? saved;
    await _show(
      tester,
      CaneyForm(
        model: model,
        proposePath: (path, draft) =>
            '/v/${draft['name'] ?? 'passwords'}.vault',
        onSave: (draft) {
          saved = draft.read('store.file');
          return const {};
        },
      ),
    );
    // Never drawn, and the group it is in was not there to be written into.
    expect(model.holds('store'), isFalse);
    model.setValue('store', <String, Object?>{});
    await tester.pumpAndSettle();
    expect(model.read('store.file'), '/v/passwords.vault');
    // Renamed, and saved before a frame.
    model.setValue('name', 'home');
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(saved, '/v/home.vault');
  });

  testWidgets('a chosen path that equals the proposal stops following', (
    tester,
  ) async {
    final before = FileSelectorPlatform.instance;
    FileSelectorPlatform.instance = _Chooser()..made = '/v/passwords.vault';
    addTearDown(() => FileSelectorPlatform.instance = before);
    final model = draftOf(_vault);
    await _show(tester, CaneyForm(model: model, proposePath: _byName));
    await tester.tap(_button('file'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('A new file'));
    await tester.pumpAndSettle();
    await tester.enterText(field('name'), 'home');
    await tester.pumpAndSettle();
    await _unfocus(tester);
    expect(model.read('file'), '/v/passwords.vault');
  });

  testWidgets('a proposal taken again stays a change of the person', (
    tester,
  ) async {
    _noChoosers();
    final outside = ValueNotifier('a');
    addTearDown(outside.dispose);
    final model = draftOf(_vault, value: {'file': '/old'});
    await _show(
      tester,
      CaneyForm(
        model: model,
        proposePath: (path, draft) => '/v/${outside.value}',
        proposeAgain: outside,
        onSave: (_) => const {},
      ),
    );
    await tester.tap(_button('file'));
    await tester.pumpAndSettle();
    outside.value = 'b';
    await tester.pumpAndSettle();
    expect(model.read('file'), '/v/b');
    expect(model.isChanged, isTrue);
  });

  testWidgets('the proposal is asked with no secret, held ones too', (
    tester,
  ) async {
    const schema = {
      'type': 'object',
      'required': ['file'],
      'properties': {
        'name': {'type': 'string'},
        'password': {'type': 'string', 'x-sensitive': true},
        'pin': {'type': 'string'},
        'token': {'type': 'string'},
        'keys': {
          'type': 'array',
          'items': {'type': 'string', 'x-sensitive': true},
        },
        'servers': {
          'type': 'array',
          'items': {
            'type': 'object',
            'properties': {
              'host': {'type': 'string'},
              'secret': {'type': 'string', 'x-sensitive': true},
            },
          },
        },
        'file': {'type': 'string', 'format': 'file-path'},
      },
    };
    final model = draftOf(
      schema,
      form: const {
        'fields': {
          'pin': {'widget': 'password'},
          'file': {'widget': 'file'},
        },
      },
      value: {
        'name': 'n',
        'password': 'p1',
        'pin': '1234',
        'keys': ['k1'],
        'servers': [
          {'host': 'h', 'secret': 's1'},
        ],
      },
      held: ['token'],
    );
    final asked = <Map<String, Object?>>[];
    // No placeholder given, and none is needed.
    await _show(
      tester,
      CaneyForm(
        model: model,
        proposePath: (path, draft) {
          asked.add(draft);
          return '/v/a';
        },
      ),
    );
    model.setValue('token', 'typed');
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(asked.last, {
      'name': 'n',
      'file': '/v/a',
      'servers': [
        {'host': 'h'},
      ],
    });
  });

  testWidgets('an entry added where one was removed gets a proposal', (
    tester,
  ) async {
    const schema = {
      'type': 'object',
      'properties': {
        'stores': {
          'type': 'array',
          'items': {
            'type': 'object',
            'required': ['file'],
            'properties': {
              'file': {'type': 'string', 'format': 'file-path'},
            },
          },
        },
      },
    };
    final model = draftOf(
      schema,
      value: {
        'stores': [
          {'file': '/old'},
        ],
      },
    );
    await _show(
      tester,
      CaneyForm(model: model, proposePath: (path, draft) => '/v/new'),
    );
    expect(model.read('stores[0].file'), '/old');
    model.removeFromList('stores', 0);
    await tester.pumpAndSettle();
    model.addToList('stores', <String, Object?>{});
    await tester.pumpAndSettle();
    expect(model.read('stores[0].file'), '/v/new');
  });

  testWidgets('a proposal in an entry the person adds is a change', (
    tester,
  ) async {
    const entry = {
      'type': 'object',
      'required': ['file'],
      'properties': {
        'file': {'type': 'string', 'format': 'file-path'},
      },
    };
    const list = {
      'type': 'object',
      'properties': {
        'stores': {'type': 'array', 'items': entry},
      },
    };
    const map = {
      'type': 'object',
      'properties': {
        'stores': {'type': 'object', 'additionalProperties': entry},
      },
    };
    Future<FormModel> open(
      Map<String, Object?> schema, [
      Map<String, Object?>? value,
    ]) async {
      final model = draftOf(schema, value: value);
      await _show(
        tester,
        CaneyForm(
          model: model,
          proposePath: (path, draft) => '/v/a',
          onSave: (_) => const {},
        ),
      );
      return model;
    }

    // One that was there with the draft begins with the proposal.
    final there = await open(list, {
      'stores': [<String, Object?>{}],
    });
    expect(there.read('stores[0].file'), '/v/a');
    expect(there.isChanged, isFalse);
    await back(tester);

    for (final (schema, add, path) in [
      (
        list,
        (FormModel model) => model.addToList('stores', <String, Object?>{}),
        'stores[0].file',
      ),
      (
        map,
        (FormModel model) => model.addToMap('stores', 'a', <String, Object?>{}),
        'stores[a].file',
      ),
    ]) {
      final model = await open(schema);
      add(model);
      await tester.pumpAndSettle();
      expect(model.read(path), '/v/a');
      expect(model.isChanged, isTrue);
      await back(tester);
      expect(asking, isTrue);
      await answer(tester, 'Discard');
    }
  });

  testWidgets('a proposal that throws does not hold up a save', (tester) async {
    var broken = false, saves = 0;
    final model = draftOf(const {
      'type': 'object',
      'properties': {
        'file': {'type': 'string', 'format': 'file-path'},
      },
    });
    await _show(
      tester,
      CaneyForm(
        model: model,
        proposePath: (path, draft) => broken ? throw StateError('no') : null,
        onSave: (_) {
          saves++;
          broken = false;
          return const {};
        },
      ),
    );
    broken = true;
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(saves, 1);
    expect(tester.takeException(), isA<StateError>());
  });

  testWidgets('a field never drawn waits, where the app gives choices', (
    tester,
  ) async {
    const schema = {
      'type': 'object',
      'properties': {
        'store': {
          'type': 'object',
          'required': ['file'],
          'properties': {
            'other': {'type': 'string'},
            'file': {'type': 'string', 'format': 'file-path'},
          },
        },
      },
    };
    for (final (choices, written) in [
      (null, true),
      (
        (FormFieldSlot slot) =>
            slot.path == 'store.file' ? const FieldChoices(['/x']) : null,
        false,
      ),
    ]) {
      final model = draftOf(
        schema,
        form: const {
          'fields': {
            'store': {'widget': 'dialog'},
          },
        },
        value: {
          'store': {'other': 'o'},
        },
      );
      await _show(
        tester,
        CaneyForm(
          model: model,
          proposePath: (path, draft) => '/v/a',
          choicesFor: choices,
        ),
      );
      expect(model.holds('store.file'), written);
      await back(tester);
    }
  });

  testWidgets('the proposal sees only what the schema tells apart', (
    tester,
  ) async {
    const account = {
      'type': 'object',
      'x-variant-tag': 'type',
      'oneOf': [
        {
          'properties': {
            'type': {'const': 'local'},
            'user': {'type': 'string'},
            'password': {'type': 'string', 'x-sensitive': true},
          },
        },
      ],
    };
    const schema = {
      'type': 'object',
      r'$defs': {
        'secret': {'type': 'string', 'x-sensitive': true},
      },
      'properties': {
        'who': {'type': 'string'},
        'referenced': {r'$ref': r'#/$defs/secret'},
        'known': account,
        'unknown': account,
        'open': {'type': 'object'},
        'any': <String, Object?>{},
        'env': {
          'type': 'object',
          'additionalProperties': {'type': 'string'},
        },
        'servers': {
          'type': 'array',
          'items': {
            'type': 'object',
            'properties': {
              'host': {'type': 'string'},
              'token': {'type': 'string'},
            },
          },
        },
        'file': {'type': 'string', 'format': 'file-path'},
      },
    };
    final model = draftOf(
      schema,
      value: {
        'who': 'w',
        'referenced': 'p0',
        'known': {'type': 'local', 'user': 'u', 'password': 'p1'},
        'unknown': {'type': 'gone', 'password': 'p2'},
        'open': {'password': 'p3'},
        'any': 'p4',
        'env': {'A': '1'},
        'servers': [
          {'host': 'one'},
          {'host': 'two'},
        ],
      },
      held: ['servers[1].token'],
    );
    final asked = <Map<String, Object?>>[];
    await _show(
      tester,
      CaneyForm(
        model: model,
        proposePath: (path, draft) {
          asked.add(draft);
          return null;
        },
      ),
    );
    // The held entry moves, and a person types over what is held.
    model.removeFromList('servers', 0);
    model.setValue('servers[0].token', 'typed');
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(asked.last, {
      'who': 'w',
      'known': {'type': 'local', 'user': 'u'},
      'env': {'A': '1'},
      'servers': [
        {'host': 'two'},
      ],
    });
  });

  testWidgets('a refused chooser brings no mended refusal back', (
    tester,
  ) async {
    final before = FileSelectorPlatform.instance;
    FileSelectorPlatform.instance = _Chooser()..refuses = true;
    addTearDown(() => FileSelectorPlatform.instance = before);
    final model = draftOf(const {
      'type': 'object',
      'properties': {
        'name': {'type': 'string'},
        'folder': {'type': 'string', 'format': 'folder-path'},
      },
    });
    await _show(
      tester,
      CaneyForm(model: model, onSave: (_) => const {'name': 'Taken'}),
    );
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(find.text('Taken'), findsOneWidget);
    await tester.enterText(field('name'), 'other');
    await tester.pumpAndSettle();
    await tester.tap(_button('folder'));
    await tester.pumpAndSettle();
    expect(find.text('The chooser could not give a path.'), findsOneWidget);
    expect(find.text('Taken'), findsNothing);
  });
}

class _Told extends Listenable {
  final _listeners = <VoidCallback>[];
  int get listeners => _listeners.length;
  void tell() {
    for (final listener in [..._listeners]) {
      listener();
    }
  }

  @override
  void addListener(VoidCallback listener) => _listeners.add(listener);

  @override
  void removeListener(VoidCallback listener) => _listeners.remove(listener);
}

class _Chooser extends FileSelectorPlatform {
  String? suggested;
  String made = '/made';
  bool refuses = false;

  @override
  Future<XFile?> openFile({
    List<XTypeGroup>? acceptedTypeGroups,
    String? initialDirectory,
    String? confirmButtonText,
  }) async => XFile('/there');

  @override
  Future<FileSaveLocation?> getSaveLocation({
    List<XTypeGroup>? acceptedTypeGroups,
    SaveDialogOptions options = const SaveDialogOptions(),
  }) async {
    suggested = options.suggestedName;
    return FileSaveLocation(made);
  }

  @override
  Future<String?> getDirectoryPathWithOptions(FileDialogOptions options) async {
    if (refuses) throw UnimplementedError();
    return '/folder';
  }
}
