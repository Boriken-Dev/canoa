// What an app puts above the fields of a dialog, and hands through to them.

import 'dart:async';
import 'dart:ui' show AppExitResponse;

import 'package:caney/shell.dart';
import 'package:caney_forms/caney_forms.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:guatiao_flutter/guatiao_flutter.dart' show IntakeFormView;
import 'package:material_ui/material_ui.dart';

import 'form_test.dart' show field;
import 'support.dart';

const _schemas = {
  'password': {
    'type': 'object',
    'properties': {
      'password': {'type': 'string', 'x-sensitive': true},
    },
  },
  'ssh': {
    'type': 'object',
    'required': ['file'],
    'properties': {
      'file': {'type': 'string', 'format': 'file-path'},
    },
  },
};

typedef _Save = FutureOr<Map<String, String>?> Function(
  BuildContext context,
  String name,
  String kind,
  FormModel draft,
);

/// A dialog with a name and a kind above the fields of the kind chosen.
class _NewSecret extends StatefulWidget {
  const _NewSecret(this.save);

  final _Save save;

  @override
  State<_NewSecret> createState() => _NewSecretState();
}

class _NewSecretState extends State<_NewSecret> {
  final name = TextEditingController();
  var kind = 'password';
  // One draft a kind, so that what was typed is there on the way back.
  final drafts = <String, FormModel>{};
  FormModel get draft => drafts[kind] ??= FormModel(schema: _schemas[kind]!);

  void choose(String next) => setState(() => kind = next);

  @override
  void dispose() {
    name.dispose();
    for (final draft in drafts.values) {
      draft.dispose();
    }
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => CaneyForm(
    model: draft,
    saveLabel: 'Add',
    above: Column(
      children: [
        Builder(
          // A context below the form, for Enter to save from here.
          builder: (context) => TextField(
            key: const Key('name'),
            controller: name,
            decoration: const InputDecoration(labelText: 'Name'),
            onSubmitted: (_) => CaneyForm.save(context),
          ),
        ),
        SegmentedChoice(
          label: 'Kind',
          options: const [
            SegmentOption(value: 'password', label: 'Password'),
            SegmentOption(value: 'ssh', label: 'SSH key'),
          ],
          selected: kind,
          onChanged: choose,
        ),
      ],
    ),
    ownChanged: () =>
        name.text.isNotEmpty ||
        kind != 'password' ||
        drafts.values.any(
          (draft) => draft.isChanged || draft.pendingEntries.isNotEmpty,
        ),
    proposePath: (path, _) => '/keys/${name.text}',
    proposeAgain: name,
    onSave: (draft) => widget.save(context, name.text, kind, draft),
  );
}

/// Opens a dialog of [builder]; what it completes with goes to the list
/// returned.
Future<List<bool?>> _open(
  WidgetTester tester,
  WidgetBuilder builder, {
  Widget? leading,
  double maxWidth = 560,
}) async {
  final results = <bool?>[];
  await tester.pumpWidget(
    MaterialApp(
      home: Builder(
        builder: (context) => Scaffold(
          body: TextButton(
            onPressed: () => unawaited(
              showCaneyFormDialog(
                context,
                title: 'New secret',
                builder: builder,
                leading: leading,
                maxWidth: maxWidth,
              ).then(results.add),
            ),
            child: const Text('Open'),
          ),
        ),
      ),
    ),
  );
  await tester.tap(find.text('Open'));
  await tester.pumpAndSettle();
  return results;
}

_NewSecretState _state(WidgetTester tester) =>
    tester.state(find.byType(_NewSecret));

final _name = find.byKey(const Key('name'));

bool _typing(WidgetTester tester, Finder finder) => tester
    .widget<EditableText>(
      find.descendant(of: finder, matching: find.byType(EditableText)),
    )
    .focusNode
    .hasFocus;

bool _holdsFocus(WidgetTester tester, Finder finder) {
  final at = FocusManager.instance.primaryFocus!.context!;
  final target = tester.element(finder);
  var found = identical(at, target);
  at.visitAncestorElements((element) {
    found = found || identical(element, target);
    return !found;
  });
  return found;
}

Future<void> _press(WidgetTester tester, String text) async {
  await tester.tap(find.text(text));
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('what stands above the fields counts, and a kind changes them', (
    tester,
  ) async {
    Object? saved;
    var results = await _open(
      tester,
      (_) => _NewSecret((_, _, _, _) => const {}),
    );
    await _press(tester, 'Close');
    expect(asking, isFalse);
    expect(results, [null]);

    results = await _open(
      tester,
      (_) => _NewSecret((_, name, kind, draft) {
        saved = (name, kind, draft.read('file'));
        return const {};
      }),
    );
    await tester.enterText(_name, 'web');
    await _press(tester, 'Close');
    expect(asking, isTrue);
    await answer(tester, 'Keep editing');

    await tester.tap(_name);
    await tester.pumpAndSettle();
    _state(tester).choose('ssh');
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    // The app's part stays as it was, and the new draft gets its proposal.
    expect(_typing(tester, _name), isTrue);
    expect(field('password'), findsNothing);
    expect(_state(tester).draft.read('file'), '/keys/web');
    expect(_state(tester).draft.isChanged, isFalse);
    await _press(tester, 'Add');
    expect(saved, ('web', 'ssh', '/keys/web'));
    expect(results, [true]);
  });

  testWidgets('what was typed is there on the way back to a kind', (
    tester,
  ) async {
    await _open(tester, (_) => _NewSecret((_, _, _, _) => const {}));
    await _press(tester, 'SSH key');
    await tester.enterText(field('file'), '/k');
    await _press(tester, 'Password');
    // Nothing shown differs, and there is still something to lose.
    await _press(tester, 'Close');
    expect(asking, isTrue);
    await answer(tester, 'Keep editing');
    await tester.enterText(field('password'), 'hunter2');
    await _press(tester, 'SSH key');
    expect(_state(tester).draft.read('file'), '/k');
    await _press(tester, 'Password');
    expect(_state(tester).draft.read('password'), 'hunter2');
  });

  for (final (name, said, there) in [
    (
      'refused',
      const {'second': 'No'},
      find.byKey(const Key('form-field-second')),
    ),
    ('nothing saved', null, find.widgetWithText(FilledButton, 'Save')),
  ]) {
    testWidgets('with a remote, a page after a slow save, $name', (
      tester,
    ) async {
      final slow = Completer<Map<String, String>?>();
      final model = draftOf(otherFields);
      await pushPage(
        tester,
        (_) => ListView(
          children: [CaneyForm(model: model, onSave: (_) => slow.future)],
        ),
        tv: true,
      );
      Focus.of(tester.element(find.text('Save'))).requestFocus();
      await tester.pump();
      await tester.tap(find.text('Save'));
      await tester.pump(const Duration(seconds: 1));
      slow.complete(said);
      await tester.pumpAndSettle();
      expect(_holdsFocus(tester, there), isTrue);
    });
  }

  testWidgets('Enter in a box of the app\'s own saves, one at a time', (
    tester,
  ) async {
    final slow = Completer<Map<String, String>?>();
    var saves = 0;
    await _open(
      tester,
      (_) => _NewSecret((_, _, _, _) {
        saves++;
        return slow.future;
      }),
    );
    await tester.enterText(_name, 'web');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pump();
    expect(saves, 1);
    CaneyForm.save(tester.element(_name));
    await tester.pump();
    expect(saves, 1);
    slow.complete(const {'': 'Name taken'});
    await tester.pumpAndSettle();
    expect(find.text('Name taken'), findsOneWidget);
    expect(_state(tester).name.text, 'web');
  });

  testWidgets('a held secret has no text and is held, as a typed one is', (
    tester,
  ) async {
    final model = draftOf(
      const {
        'type': 'object',
        'properties': {
          'password': {'type': 'string', 'x-sensitive': true},
        },
      },
      held: ['password'],
    );
    expect(model.text('password'), isNull);
    expect(model.holds('password'), isTrue);
    model.setText('password', 'hunter2');
    expect(model.text('password'), 'hunter2');
    expect(model.holds('password'), isTrue);
  });

  testWidgets('a busy form is held, asks as before and gives focus back', (
    tester,
  ) async {
    final model = draftOf(oneField);
    final busy = ValueNotifier(false);
    addTearDown(busy.dispose);
    var saves = 0;
    await _open(
      tester,
      (_) => ValueListenableBuilder(
        valueListenable: busy,
        builder: (context, busy, _) => CaneyForm(
          model: model,
          busy: busy,
          onSave: (_) {
            saves++;
            return const {};
          },
        ),
      ),
    );
    await tester.enterText(field('name'), 'web');
    busy.value = true;
    await tester.pumpAndSettle();
    expect(_typing(tester, field('name')), isFalse);
    expect(tester.widget<TextField>(field('name')).enabled, isFalse);
    expect(
      tester.widget<FilledButton>(find.byType(FilledButton)).onPressed,
      isNull,
    );
    CaneyForm.save(tester.element(field('name')));
    await tester.pumpAndSettle();
    expect(saves, 0);
    await _press(tester, 'Close');
    expect(asking, isTrue);
    await answer(tester, 'Keep editing');
    busy.value = false;
    await tester.pumpAndSettle();
    expect(_typing(tester, field('name')), isTrue);
  });

  testWidgets('a refused save is told once, whoever refused', (tester) async {
    final model = draftOf(const {
      'type': 'object',
      'required': ['name'],
      'properties': {
        'name': {'type': 'string'},
        'ports': {
          'type': 'array',
          'items': {'type': 'integer'},
        },
      },
    });
    final told = <Map<String, String>>[];
    await _open(
      tester,
      (_) => CaneyForm(
        model: model,
        problems: const {'name': 'Known as it opens'},
        onRefused: told.add,
        onSave: (_) => const {'name': 'Name taken'},
      ),
    );
    expect(told, isEmpty);
    await tester.enterText(find.byKey(const Key('form-add-ports')), 'oops');
    await _press(tester, 'Save');
    expect(told, [
      {'name': 'This is needed.', 'ports': 'A whole number, please.'},
    ]);
    await tester.enterText(find.byKey(const Key('form-add-ports')), '');
    await tester.enterText(field('name'), 'web');
    await _press(tester, 'Save');
    expect(told.skip(1), [
      {'name': 'Name taken'},
    ]);
  });

  testWidgets('the app draws helps, notes and reasons', (tester) async {
    final model = draftOf(const {
      'type': 'object',
      'properties': {
        'name': {'type': 'string', 'description': 'A help'},
        'on': {'type': 'boolean'},
      },
    });
    await _open(
      tester,
      (_) => CaneyForm(
        model: model,
        notes: const {'name': 'A note'},
        unavailable: const {'on': 'A reason'},
        prose: (context, text, style) => Text('> $text', style: style),
      ),
    );
    for (final said in ['> A help', '> A note', '> A reason']) {
      expect(find.text(said), findsOneWidget);
    }
  });

  testWidgets('a dialog waits for its form, whose title may change', (
    tester,
  ) async {
    final draft = ValueNotifier<FormModel?>(null);
    addTearDown(draft.dispose);
    final title = ValueNotifier('Edit web');
    addTearDown(title.dispose);
    Widget dialog(BuildContext context) => ListenableBuilder(
      listenable: Listenable.merge([draft, title]),
      builder: (context, _) => switch (draft.value) {
        null => const CaneyFormWaiting(child: CircularProgressIndicator()),
        final model => CaneyForm(
          model: model,
          title: title.value,
          onSave: (_) => const {},
        ),
      },
    );
    final results = <bool?>[];
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () => unawaited(
              showCaneyFormDialog(
                context,
                title: 'Edit',
                builder: dialog,
              ).then(results.add),
            ),
            child: const Text('Open'),
          ),
        ),
      ),
    );
    Future<void> open() async {
      await tester.tap(find.text('Open'));
      // The progress never settles.
      await tester.pump(const Duration(seconds: 1));
    }

    await open();
    expect(find.text('Edit'), findsOneWidget);
    expect(find.text('Save'), findsNothing);
    await tester.tap(find.text('Close'));
    await tester.pumpAndSettle();
    expect(results, [null]);
    await open();
    draft.value = draftOf(oneField);
    await tester.pumpAndSettle();
    expect(find.text('Edit web'), findsOneWidget);
    expect(find.text('Save'), findsOneWidget);
    title.value = 'Edit mail';
    await tester.pumpAndSettle();
    expect(find.text('Edit mail'), findsOneWidget);
  });

  testWidgets('a save that runs holds the app part; a refusal frees it', (
    tester,
  ) async {
    final slow = Completer<Map<String, String>>();
    await _open(tester, (_) => _NewSecret((_, _, _, _) => slow.future));
    await tester.enterText(_name, 'web');
    await tester.tap(find.text('Add'));
    await tester.pump();
    await tester.tap(find.text('SSH key'), warnIfMissed: false);
    await tester.tap(_name, warnIfMissed: false);
    await tester.pump(const Duration(seconds: 1));
    expect(_state(tester).kind, 'password');
    expect(_typing(tester, _name), isFalse);
    slow.complete(const {'': 'Name taken'});
    await tester.pumpAndSettle();
    expect(find.text('Name taken'), findsOneWidget);
    expect(_state(tester).name.text, 'web');
    await _press(tester, 'SSH key');
    expect(_state(tester).kind, 'ssh');
  });

  testWidgets('onSave may ask, and answer null: nothing saved, nothing said', (
    tester,
  ) async {
    final results = await _open(
      tester,
      (_) => _NewSecret((context, _, _, _) async {
        await showDialog<void>(
          context: context,
          builder: (context) => AlertDialog(
            title: const Text('Replace it?'),
            actions: [
              TextButton(
                onPressed: () => Navigator.of(context).pop(),
                child: const Text('Cancel'),
              ),
            ],
          ),
        );
        return null;
      }),
    );
    await tester.enterText(_name, 'web');
    await _press(tester, 'Add');
    await _press(tester, 'Cancel');
    expect(find.text('New secret'), findsOneWidget);
    expect(results, isEmpty);
    expect(find.text('The form could not be saved.'), findsNothing);
    await _press(tester, 'Close');
    expect(asking, isTrue);
  });

  for (final (name, said) in [
    ('saved', const <String, String>{}),
    ('refused', const {'password': 'Too short'}),
  ]) {
    testWidgets('a draft put in place while a save runs, $name', (
      tester,
    ) async {
      final slow = Completer<Map<String, String>>();
      final results = await _open(
        tester,
        (_) => _NewSecret((_, _, _, _) => slow.future),
      );
      await tester.enterText(_name, 'web');
      await tester.tap(find.text('Add'));
      await tester.pump();
      _state(tester).choose('ssh');
      await tester.pump();
      // The save goes on: no second one, and leaving asks about it.
      await _press(tester, 'Close');
      expect(find.text('Still saving'), findsOneWidget);
      await answer(tester, 'Keep waiting');
      slow.complete(said);
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      if (said.isEmpty) {
        expect(results, [true]);
      } else {
        // About the draft that was saved, so of no field of this one.
        expect(find.text('Too short'), findsOneWidget);
        expect(results, isEmpty);
        await _press(tester, 'Close');
        expect(asking, isTrue);
      }
    });
  }

  testWidgets('a window closes once the save answers, app part and all', (
    tester,
  ) async {
    final slow = Completer<Map<String, String>>();
    await _open(tester, (_) => _NewSecret((_, _, _, _) => slow.future));
    await tester.enterText(_name, 'web');
    await tester.tap(find.text('Add'));
    await tester.pump();
    AppExitResponse? said;
    unawaited(tester.binding.handleRequestAppExit().then((a) => said = a));
    await tester.pumpAndSettle();
    slow.complete(const {});
    await tester.pumpAndSettle();
    expect(said, AppExitResponse.exit);
  });

  testWidgets('the app part of a page is asked about on Back', (tester) async {
    final model = draftOf(oneField);
    var ticked = false;
    await pushPage(
      tester,
      (_) => ListView(
        children: [
          CaneyForm(
            model: model,
            above: StatefulBuilder(
              builder: (context, set) => Checkbox(
                value: ticked,
                onChanged: (to) => set(() => ticked = to!),
              ),
            ),
            ownChanged: () => ticked,
            onSave: (_) => const {},
          ),
        ],
      ),
    );
    await tester.tap(find.byType(Checkbox));
    await tester.pumpAndSettle();
    await back(tester);
    expect(asking, isTrue);
  });

  testWidgets('a secret field of the app takes a place, dots until it is one', (
    tester,
  ) async {
    final model = draftOf(const {
      'type': 'object',
      'properties': {
        'password': {
          'type': 'string',
          'x-sensitive': true,
          'title': 'Password',
        },
      },
    });
    await _open(
      tester,
      (_) => CaneyForm(
        model: model,
        fieldBuilder: (context, slot, standard) =>
            slot.path == 'password' ? _Place(slot) : null,
        onSave: (_) => const {'password': 'Not a place'},
      ),
    );
    final box = find.byKey(const Key('place'));
    EditableText typed() => tester.widget(
      find.descendant(of: box, matching: find.byType(EditableText)),
    );
    expect(find.text('Password'), findsOneWidget);
    await tester.enterText(box, 'hunter2');
    await tester.pumpAndSettle();
    expect(typed().obscureText, isTrue);
    await tester.enterText(box, 'file:/k');
    await tester.pumpAndSettle();
    expect(typed().obscureText, isFalse);
    typed().focusNode.unfocus();
    await tester.pumpAndSettle();
    await _press(tester, 'Save');
    expect(find.text('Not a place'), findsOneWidget);
    expect(_typing(tester, box), isTrue);
    expect(model.read('password'), 'file:/k');
  });

  testWidgets('a field is taken apart as the focus leaves it, at Save too', (
    tester,
  ) async {
    final model = draftOf(const {
      'type': 'object',
      'required': ['host'],
      'properties': {
        'address': {'type': 'string'},
        'user': {'type': 'string'},
        'host': {'type': 'string'},
      },
    });
    Object? saved;
    await _open(
      tester,
      (_) => CaneyForm(
        model: model,
        fieldBuilder: (context, slot, standard) {
          if (slot.path != 'address') return null;
          return Focus(
            canRequestFocus: false,
            skipTraversal: true,
            onFocusChange: (has) {
              final parts = (slot.model.text('address') ?? '').split('@');
              if (has || parts.length != 2) return;
              slot.model.setText('user', parts[0]);
              slot.model.setText('host', parts[1]);
              slot.remove();
            },
            child: standard,
          );
        },
        onSave: (draft) {
          saved = (draft.read('user'), draft.read('host'));
          return const {};
        },
      ),
    );
    await tester.enterText(field('address'), 'me@box');
    await _press(tester, 'Save');
    expect(saved, ('me', 'box'));
  });

  testWidgets('a button under a path field uses none instead', (tester) async {
    final model = draftOf(_schemas['ssh']!);
    await pushPage(
      tester,
      (_) => ListView(
        children: [
          CaneyForm(
            model: model,
            localPathPickers: false,
            proposePath: (path, draft) => '/keys/a',
            fieldBuilder: (context, slot, standard) => Column(
              children: [
                standard,
                TextButton(
                  onPressed: slot.remove,
                  child: const Text('Use none instead'),
                ),
              ],
            ),
          ),
        ],
      ),
    );
    // It follows the proposal, and the form's button is part of the drawing.
    expect(model.read('file'), '/keys/a');
    expect(find.byKey(const Key('form-pick-file')), findsOneWidget);
    await _press(tester, 'Use none instead');
    expect(model.holds('file'), isFalse);
  });

  testWidgets('a path field the app draws follows, never under the hands', (
    tester,
  ) async {
    final model = draftOf(_schemas['ssh']!);
    final outside = ValueNotifier('a');
    addTearDown(outside.dispose);
    final own = TextEditingController();
    addTearDown(own.dispose);
    await pushPage(
      tester,
      (_) => ListView(
        children: [
          CaneyForm(
            model: model,
            proposePath: (path, draft) => '/keys/${outside.value}',
            proposeAgain: outside,
            fieldBuilder: (context, slot, standard) =>
                TextField(key: const Key('own'), controller: own),
          ),
        ],
      ),
    );
    expect(model.read('file'), '/keys/a');
    await tester.tap(find.byKey(const Key('own')));
    await tester.pumpAndSettle();
    outside.value = 'b';
    await tester.pumpAndSettle();
    expect(model.read('file'), '/keys/a');
    FocusManager.instance.primaryFocus?.unfocus();
    await tester.pumpAndSettle();
    expect(model.read('file'), '/keys/b');
  });

  testWidgets('notes, unavailable fields and an unset choice reach the form', (
    tester,
  ) async {
    final model = draftOf(const {
      'type': 'object',
      'required': ['file'],
      'properties': {
        'file': {'type': 'string', 'format': 'file-path'},
        'other': {'type': 'string', 'format': 'file-path'},
        'on': {'type': 'boolean'},
      },
    });
    await _open(
      tester,
      (_) => CaneyForm(
        model: model,
        localPathPickers: false,
        proposePath: (path, draft) => path == 'file' ? '/keys/a' : null,
        notes: const {'other': 'Kept apart.'},
        unavailable: const {'file': 'Set by policy'},
        unsetChoice: true,
      ),
    );
    expect(model.holds('file'), isFalse);
    expect(find.text('Set by policy'), findsOneWidget);
    expect(find.text('Kept apart.\nType the path.'), findsOneWidget);
    expect(find.text('Type the path.'), findsNothing);
    expect(find.byType(Switch), findsNothing);
    // Nothing to save: only the way out.
    expect(find.text('Save'), findsNothing);
    await _press(tester, 'Close');
    expect(find.text('New secret'), findsNothing);
  });

  testWidgets('the latest judgement is shown, the app\'s or a save\'s', (
    tester,
  ) async {
    final model = draftOf(const {
      'type': 'object',
      'properties': {
        'one': {'type': 'string'},
        'two': {
          'type': 'string',
          'enum': ['a', 'b'],
        },
      },
    });
    final found = ValueNotifier({'one': 'Taken'});
    addTearDown(found.dispose);
    await _open(
      tester,
      (_) => ValueListenableBuilder(
        valueListenable: found,
        builder: (context, problems, _) => CaneyForm(
          model: model,
          // Another map of the same content at each build.
          problems: {...problems},
          unavailableChoices: const {
            'two': {'b': 'Locked'},
          },
          onSave: (_) => {'two': 'Refused'},
        ),
      ),
    );
    expect(find.text('Taken'), findsOneWidget);
    expect(
      tester
          .widget<IntakeFormView>(find.byType(IntakeFormView))
          .unavailableChoices,
      {
        'two': {'b': 'Locked'},
      },
    );
    await _press(tester, 'Save');
    expect(find.text('Taken'), findsNothing);
    expect(find.text('Refused'), findsOneWidget);
    found.value = {'one': 'Taken'};
    await tester.pumpAndSettle();
    expect(find.text('Refused'), findsOneWidget);
    found.value = {'one': 'Too long'};
    await tester.pumpAndSettle();
    expect(find.text('Refused'), findsNothing);
    expect(find.text('Too long'), findsOneWidget);
  });

  testWidgets('what stands below the fields is held during a save', (
    tester,
  ) async {
    final model = draftOf(oneField);
    final saved = Completer<Map<String, String>?>();
    var ticked = 0;
    await _open(
      tester,
      (_) => CaneyForm(
        model: model,
        below: TextButton(
          onPressed: () => ticked++,
          child: const Text('Below'),
        ),
        ownChanged: () => ticked > 0,
        onSave: (_) => saved.future,
      ),
    );
    await _press(tester, 'Below');
    expect(ticked, 1);
    final below = tester.getCenter(find.text('Below'));
    expect(below.dy, lessThan(tester.getCenter(find.text('Save')).dy));
    expect(
      below.dy,
      greaterThan(tester.getBottomLeft(find.byType(IntakeFormView)).dy),
    );
    await tester.tap(find.text('Save'));
    await tester.pump();
    await tester.tapAt(below);
    await tester.pump();
    expect(ticked, 1);
    saved.complete(null);
    await tester.pumpAndSettle();
    await _press(tester, 'Close');
    expect(find.text('Discard changes?'), findsOneWidget);
  });

  testWidgets('the dialog takes the app\'s word, icon and width', (
    tester,
  ) async {
    final model = draftOf(oneField);
    await _open(
      tester,
      (_) => CaneyForm(model: model, saveLabel: 'Keep', onSave: (_) => null),
      leading: const Icon(Icons.key),
      maxWidth: 400,
    );
    expect(find.text('Keep'), findsOneWidget);
    expect(find.byIcon(Icons.key), findsOneWidget);
    expect(
      tester.getSize(find.byType(ShellDialog)).width,
      lessThanOrEqualTo(400),
    );
  });
}

/// An app's box for a field that takes the place a secret is kept.
class _Place extends StatefulWidget {
  const _Place(this.slot);

  final FormFieldSlot slot;

  @override
  State<_Place> createState() => _PlaceState();
}

class _PlaceState extends State<_Place> {
  late final _text = TextEditingController(
    text: widget.slot.model.text(widget.slot.path),
  );

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => TextField(
    key: const Key('place'),
    controller: _text,
    obscureText: !RegExp('^(secret|file):').hasMatch(_text.text),
    decoration: InputDecoration(
      labelText: widget.slot.title,
      errorText: widget.slot.problem,
    ),
    onChanged: (text) {
      setState(() {});
      widget.slot.setText(text);
    },
  );
}
