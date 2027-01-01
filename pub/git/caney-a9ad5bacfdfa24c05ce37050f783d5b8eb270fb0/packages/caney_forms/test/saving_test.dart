// What happens to a press of Save.

import 'dart:async';

import 'package:caney/shell.dart';
import 'package:caney_forms/caney_forms.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'form_test.dart' show field, openDialog;
import 'support.dart';

void main() {
  Widget pageForm(FormModel model, FormSave onSave) => ListView(
    children: [CaneyForm(model: model, onSave: onSave)],
  );

  testWidgets('Save stays below a long form, and a remote passes no field', (
    tester,
  ) async {
    const many = 24;
    final model = draftOf({
      'type': 'object',
      'properties': {
        for (var n = 0; n < many; n++) 'on$n': {'type': 'boolean'},
      },
    });
    var saves = 0;
    await pushPage(
      tester,
      tv: true,
      (_) => CaneyForm(
        model: model,
        fills: true,
        padding: const EdgeInsets.all(16),
        onSave: (_) {
          saves++;
          return const {};
        },
      ),
    );
    final save = find.widgetWithText(FilledButton, 'Save');
    final foot = tester.getRect(save);
    expect(foot.bottom, lessThan(600));
    final fields = find.byType(Switch, skipOffstage: false);
    expect(fields, findsNWidgets(many));
    expect(tester.getRect(fields.last).top, greaterThan(600));

    // The switches the focus came to, and -1 for Save.
    final walked = <int>[];
    while (walked.length < 2 * many && walked.lastOrNull != -1) {
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await tester.pumpAndSettle();
      final at = FocusManager.instance.primaryFocus!.rect;
      walked.add(
        at.overlaps(foot)
            ? -1
            : [
                for (var n = 0; n < many; n++)
                  if (at.overlaps(tester.getRect(fields.at(n)))) n,
              ].single,
      );
    }
    expect(walked, [for (var n = 0; n < many; n++) n, -1]);
    expect(tester.getRect(save), foot);
    await tester.sendKeyEvent(LogicalKeyboardKey.select);
    await tester.pumpAndSettle();
    expect(saves, 1);
  });

  testWidgets('an Error in onSave ends the saving and is reported', (
    tester,
  ) async {
    final model = draftOf(oneField);
    await openDialog(tester, model, onSave: (_) => throw StateError('boom'));
    await tester.enterText(field('name'), 'x');
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(tester.takeException(), isA<StateError>());
    expect(find.text('Saving…'), findsNothing);
    expect(find.text('The form could not be saved.'), findsOneWidget);
    await back(tester);
    expect(asking, isTrue);
  });

  testWidgets('an Exception in onSave is reported too', (tester) async {
    final model = draftOf(oneField);
    await openDialog(
      tester,
      model,
      onSave: (_) async => throw const FormatException('no'),
    );
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(tester.takeException(), isA<FormatException>());
    expect(find.text('The form could not be saved.'), findsOneWidget);
  });

  testWidgets('a refusal shows after onSave touched the draft', (tester) async {
    final model = draftOf(oneField);
    await openDialog(
      tester,
      model,
      onSave: (draft) {
        draft.partsChanged();
        return const {'name': 'Already used'};
      },
    );
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(find.text('Already used'), findsOneWidget);
  });

  testWidgets('a save that trims the draft closes the dialog', (tester) async {
    final model = draftOf(oneField);
    await openDialog(
      tester,
      model,
      onSave: (draft) {
        draft.setValue('name', 'x');
        return const {};
      },
    );
    await tester.enterText(field('name'), ' x ');
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(find.text('Edit record'), findsNothing);
  });

  testWidgets('a save that pushed a page closes the dialog under it', (
    tester,
  ) async {
    final model = draftOf(oneField);
    await openDialog(
      tester,
      model,
      onSave: (_) {
        final navigator = Navigator.of(
          tester.element(find.text('Edit record')),
          rootNavigator: true,
        );
        unawaited(
          navigator.push(
            MaterialPageRoute<void>(builder: (_) => const Text('Saved record')),
          ),
        );
        return const {};
      },
    );
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(find.text('Saved record'), findsOneWidget);
    expect(find.text('Edit record', skipOffstage: false), findsNothing);
  });

  for (final dialog in [true, false]) {
    testWidgets('a refusal of the whole form is shown, dialog: $dialog', (
      tester,
    ) async {
      final semantics = tester.ensureSemantics();
      final model = draftOf(manyFields);
      if (dialog) {
        await openDialog(tester, model, onSave: (_) => const {'': 'Rejected'});
        await tester.ensureVisible(field('f24'));
      } else {
        await pushPage(
          tester,
          (_) => pageForm(model, (_) => const {'': 'Rejected'}),
        );
        await tester.scrollUntilVisible(
          find.text('Save'),
          300,
          scrollable: find.byType(Scrollable).first,
        );
      }
      await tester.pumpAndSettle();
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      expect(find.text('Rejected').hitTestable(), findsOneWidget);
      // One node says it, as it comes.
      expect(find.semantics.byLabel('Rejected'), findsOne);
      expect(
        tester.getSemantics(find.text('Rejected')),
        isSemantics(label: 'Rejected', isLiveRegion: true),
      );
      semantics.dispose();
    });
  }

  testWidgets('a page says it saved through the notices', (tester) async {
    final notices = ShellNotices();
    addTearDown(notices.dispose);
    final model = draftOf(oneField);
    await pushPage(
      tester,
      notices: notices,
      (_) => pageForm(model, (_) => const {}),
    );
    await tester.enterText(field('name'), 'saved');
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(notices.current?.text, 'Saved');
    expect(notices.current?.kind, NoticeKind.success);
    expect(tester.takeAnnouncements(), isEmpty);
    await back(tester);
    expect(find.text('Go'), findsOneWidget);
  });

  testWidgets('a page without notices says it to a screen reader', (
    tester,
  ) async {
    final model = draftOf(oneField);
    await pushPage(tester, (_) => pageForm(model, (_) => const {}));
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(tester.takeAnnouncements().map((said) => said.message), ['Saved']);
  });

  testWidgets('Enter in a one-line field saves a dialog', (tester) async {
    final model = draftOf(oneField);
    var saves = 0;
    await openDialog(
      tester,
      model,
      onSave: (_) {
        saves++;
        return const {};
      },
    );
    await tester.enterText(field('name'), 'x');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(saves, 1);
    expect(find.text('Edit record'), findsNothing);
  });

  testWidgets('Enter does not save a page', (tester) async {
    final model = draftOf(oneField);
    var saves = 0;
    await pushPage(
      tester,
      (_) => pageForm(model, (_) {
        saves++;
        return const {};
      }),
    );
    await tester.enterText(field('name'), 'x');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(saves, 0);
  });

  testWidgets('a slow save runs once and resists dismissal', (tester) async {
    final model = draftOf(oneField);
    var calls = 0;
    final slow = Completer<Map<String, String>>();
    await openDialog(
      tester,
      model,
      onSave: (_) {
        calls++;
        return slow.future;
      },
    );
    await tester.enterText(field('name'), 'x');
    await tester.tap(find.text('Save'));
    await tester.tap(find.text('Save'), warnIfMissed: false);
    await tester.pump();
    // Leaving is asked about, and never as changes to drop.
    for (final leave in [
      () => tester.binding.handlePopRoute(),
      () => tester.tapAt(const Offset(5, 5)),
    ]) {
      await leave();
      await tester.pumpAndSettle();
      expect((calls, asking), (1, false));
      expect(find.text('Still saving'), findsOneWidget);
      await answer(tester, 'Keep waiting');
      expect(find.text('Edit record'), findsOneWidget);
    }
    slow.complete(const {});
    await tester.pumpAndSettle();
    expect(find.text('Edit record'), findsNothing);
  });

  for (final (name, said) in [
    ('saved', const <String, String>{}),
    ('refused', const {'': 'Rejected'}),
  ]) {
    testWidgets('a remote keeps a place after Save: $name', (tester) async {
      final model = draftOf(oneField);
      final slow = Completer<Map<String, String>>();
      await pushPage(
        tester,
        tv: true,
        (_) => pageForm(model, (_) => slow.future),
      );
      final button = find.widgetWithText(FilledButton, 'Save');
      bool onButton() {
        final at = FocusManager.instance.primaryFocus?.context;
        return at != null &&
            find
                .descendant(
                  of: button,
                  matching: find.byElementPredicate((e) => e == at),
                )
                .evaluate()
                .isNotEmpty;
      }

      for (var i = 0; i < 6 && !onButton(); i++) {
        await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
        await tester.pumpAndSettle();
      }
      expect(onButton(), isTrue);
      await tester.sendKeyEvent(LogicalKeyboardKey.select);
      await tester.pump(const Duration(milliseconds: 500));
      slow.complete(said);
      await tester.pumpAndSettle();
      final now = FocusManager.instance.primaryFocus;
      expect(now is FocusScopeNode || now == null, isFalse);
    });
  }

  testWidgets('Enter in a group\'s own dialog saves nothing', (tester) async {
    final model = draftOf(
      const {
        'type': 'object',
        'properties': {
          'more': {
            'type': 'object',
            'title': 'More',
            'properties': {
              'ca': {'type': 'string'},
            },
          },
        },
      },
      form: const {
        'fields': {
          'more': {'widget': 'dialog'},
        },
      },
    );
    var saves = 0;
    final slow = Completer<Map<String, String>>();
    await openDialog(
      tester,
      model,
      onSave: (_) {
        saves++;
        return slow.future;
      },
    );
    final open = find.byKey(const Key('form-open-more'));
    final close = find.byKey(const Key('form-close-more'));
    await tester.tap(open);
    await tester.pumpAndSettle();
    await tester.enterText(field('more.ca'), 'one');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(saves, 0);
    await tester.tap(close);
    await tester.pumpAndSettle();
    // Nor is the group opened while a save runs, to be typed in.
    await tester.tap(find.text('Save'));
    await tester.pump();
    await tester.tap(open, warnIfMissed: false);
    await tester.pumpAndSettle();
    expect((saves, close.evaluate().length), (1, 0));
    slow.complete(const {});
    await tester.pumpAndSettle();
    expect(find.text('Edit record'), findsNothing);
  });

  testWidgets('a save that answers takes its question away', (tester) async {
    final model = draftOf(oneField);
    final slow = Completer<Map<String, String>>();
    await openDialog(tester, model, onSave: (_) => slow.future);
    await tester.tap(find.text('Save'));
    await tester.pump();
    await tester.tap(find.text('Close'));
    await tester.pumpAndSettle();
    expect(find.text('Still saving'), findsOneWidget);
    slow.complete(const {});
    await tester.pumpAndSettle();
    expect(find.text('Still saving'), findsNothing);
    expect(find.text('Edit record'), findsNothing);
  });

  for (final noticed in [true, false]) {
    testWidgets('a refusal after the form has gone, noticed: $noticed', (
      tester,
    ) async {
      final notices = ShellNotices();
      addTearDown(notices.dispose);
      final model = draftOf(oneField);
      final slow = Completer<Map<String, String>>();
      await pushPage(
        tester,
        language: 'es',
        notices: noticed ? notices : null,
        (_) => pageForm(model, (_) => slow.future),
      );
      await tester.tap(find.text('Guardar'));
      await tester.pump();
      await back(tester);
      expect(find.text('Todavía se está guardando'), findsOneWidget);
      await answer(tester, 'Salir');
      expect(find.text('Go'), findsOneWidget);
      slow.complete(const {'': 'Rejected secret'});
      await tester.pumpAndSettle();
      if (noticed) {
        expect(notices.current?.text, 'Rejected secret');
        expect(notices.current?.kind, NoticeKind.error);
        expect(tester.takeException(), isNull);
      } else {
        final reported = tester.takeException();
        expect(reported, isA<StateError>());
        expect('$reported', isNot(contains('secret')));
      }
    });
  }

  testWidgets('a refusal as the form leaves is noticed', (tester) async {
    final notices = ShellNotices();
    addTearDown(notices.dispose);
    final model = draftOf(oneField);
    final slow = Completer<Map<String, String>>();
    await pushPage(
      tester,
      notices: notices,
      (_) => pageForm(model, (_) => slow.future),
    );
    await tester.tap(find.text('Save'));
    await tester.pump();
    await back(tester);
    await tester.pump(const Duration(milliseconds: 600));
    await tester.tap(find.text('Leave'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 50));
    // Still there, on its way out.
    expect(find.byType(CaneyForm), findsOneWidget);
    slow.complete(const {'': 'Rejected'});
    await tester.pumpAndSettle();
    expect(find.byType(CaneyForm), findsNothing);
    expect(notices.current?.text, 'Rejected');
  });

  testWidgets('a new password stays out of the semantics tree', (tester) async {
    final semantics = tester.ensureSemantics();
    final model = draftOf(const {
      'type': 'object',
      'properties': {
        'pw': {'type': 'string', 'format': 'new-password', 'minLength': 40},
      },
    });
    await openDialog(tester, model, onSave: (_) => const {});
    await tester.enterText(field('pw'), 'hunter2secret');
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    final tree = tester
        .binding
        .renderViews
        .first
        .owner!
        .semanticsOwner!
        .rootSemanticsNode!
        .toStringDeep();
    expect(tree, isNot(contains('hunter2secret')));
    semantics.dispose();
  });
}
