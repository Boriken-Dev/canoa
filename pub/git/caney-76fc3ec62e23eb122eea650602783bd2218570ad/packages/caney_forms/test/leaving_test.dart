// Leaving a form with changes: a page, a dialog, the window.

import 'dart:async';
import 'dart:ui' show AppExitResponse;

import 'package:caney_forms/caney_forms.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'form_test.dart' show field, openDialog;
import 'support.dart';

void main() {
  Widget twoForms(FormModel a, FormModel b) => ListView(
    children: [
      CaneyForm(model: a, onSave: (_) => const {}),
      CaneyForm(model: b, onSave: (_) => const {}),
    ],
  );

  testWidgets('the second of two forms keeps its changes guarded', (
    tester,
  ) async {
    final a = draftOf(oneField), b = draftOf(otherFields);
    await pushPage(tester, (_) => twoForms(a, b));
    await tester.enterText(field('first'), 'typed');
    await back(tester);
    expect(asking, isTrue);
    await answer(tester, 'Discard');
    expect(find.text('Go'), findsOneWidget);
  });

  testWidgets('two changed forms are asked about once', (tester) async {
    final a = draftOf(oneField), b = draftOf(otherFields);
    await pushPage(tester, (_) => twoForms(a, b));
    await tester.enterText(field('name'), 'typed');
    await tester.enterText(field('first'), 'typed');
    await back(tester);
    await answer(tester, 'Keep editing');
    expect(asking, isFalse);
    await back(tester);
    await answer(tester, 'Discard');
    expect(asking, isFalse);
    expect(find.text('Go'), findsOneWidget);
  });

  testWidgets('discarding does not leave past another PopScope', (
    tester,
  ) async {
    final model = draftOf(oneField);
    var refused = 0;
    await pushPage(
      tester,
      (_) => PopScope<Object?>(
        canPop: false,
        onPopInvokedWithResult: (popped, _) {
          if (!popped) refused++;
        },
        child: ListView(
          children: [CaneyForm(model: model, onSave: (_) => const {})],
        ),
      ),
    );
    await tester.enterText(field('name'), 'edited');
    await back(tester);
    await answer(tester, 'Discard');
    expect(refused, 2);
    expect(find.byType(CaneyForm), findsOneWidget);
    // The page stayed, so the changes are still asked about.
    await back(tester);
    expect(asking, isTrue);
  });

  testWidgets('a changed form scrolled out of sight is still guarded', (
    tester,
  ) async {
    final model = draftOf(oneField);
    await pushPage(
      tester,
      (_) => ListView(
        children: [
          CaneyForm(model: model, onSave: (_) => const {}),
          const SizedBox(height: 5000),
        ],
      ),
    );
    await tester.tap(find.byType(Switch));
    await tester.pumpAndSettle();
    await tester.drag(find.byType(ListView), const Offset(0, -3000));
    await tester.pumpAndSettle();
    await back(tester);
    expect(asking, isTrue);
    await answer(tester, 'Keep editing');
    expect(model.read('on'), isTrue);
  });

  testWidgets('a form built again knows its draft was changed', (tester) async {
    final model = draftOf(oneField);
    final shown = ValueNotifier(true);
    addTearDown(shown.dispose);
    await pushPage(
      tester,
      (_) => ValueListenableBuilder(
        valueListenable: shown,
        builder: (context, on, _) => ListView(
          children: [if (on) CaneyForm(model: model, onSave: (_) => const {})],
        ),
      ),
    );
    await tester.enterText(field('name'), 'typed');
    shown.value = false;
    await tester.pumpAndSettle();
    shown.value = true;
    await tester.pumpAndSettle();
    await back(tester);
    expect(asking, isTrue);
  });

  testWidgets('a page with nothing changed may be swiped away', (tester) async {
    final model = draftOf(oneField);
    await pushPage(
      tester,
      (_) => ListView(
        children: [CaneyForm(model: model, onSave: (_) => const {})],
      ),
    );
    ModalRoute<Object?> route() =>
        ModalRoute.of(tester.element(find.byType(CaneyForm)))!;
    expect(route().popDisposition, RoutePopDisposition.pop);
    await tester.enterText(field('name'), 'x');
    await tester.pumpAndSettle();
    expect(route().popDisposition, RoutePopDisposition.doNotPop);
  });

  for (final dialog in [true, false]) {
    testWidgets('closing the window asks, dialog: $dialog', (tester) async {
      final model = draftOf(oneField);
      if (dialog) {
        await openDialog(tester, model, onSave: (_) => const {});
      } else {
        await pushPage(
          tester,
          (_) => ListView(
            children: [CaneyForm(model: model, onSave: (_) => const {})],
          ),
        );
      }
      await tester.enterText(field('name'), 'x');
      Future<AppExitResponse?> close(String button) async {
        AppExitResponse? said;
        unawaited(tester.binding.handleRequestAppExit().then((a) => said = a));
        await tester.pumpAndSettle();
        expect(said, isNull);
        await answer(tester, button);
        return said;
      }

      expect(await close('Keep editing'), AppExitResponse.cancel);
      expect(await close('Discard'), AppExitResponse.exit);
    });
  }

  testWidgets('a window with two changed forms asks once', (tester) async {
    final a = draftOf(oneField), b = draftOf(otherFields);
    await pushPage(tester, (_) => twoForms(a, b));
    await tester.enterText(field('name'), 'x');
    await tester.enterText(field('first'), 'y');
    AppExitResponse? said;
    unawaited(tester.binding.handleRequestAppExit().then((a) => said = a));
    await tester.pumpAndSettle();
    await answer(tester, 'Discard');
    expect((said, asking), (AppExitResponse.exit, false));
  });

  testWidgets('closing the window while a save runs asks', (tester) async {
    final model = draftOf(oneField);
    final slow = Completer<Map<String, String>>();
    await openDialog(tester, model, onSave: (_) => slow.future);
    await tester.tap(find.text('Save'));
    await tester.pump();
    AppExitResponse? said;
    Future<void> close() async {
      said = null;
      unawaited(tester.binding.handleRequestAppExit().then((a) => said = a));
      await tester.pumpAndSettle();
      expect(said, isNull);
      expect(find.text('Still saving'), findsOneWidget);
    }

    await close();
    await answer(tester, 'Keep waiting');
    expect(said, AppExitResponse.cancel);
    // The save answers as the question stands: nothing is left to ask.
    await close();
    slow.complete(const {});
    await tester.pumpAndSettle();
    expect(find.text('Still saving'), findsNothing);
    expect(said, AppExitResponse.exit);
  });

  for (final window in [true, false]) {
    testWidgets('one question beside a save that runs, window: $window', (
      tester,
    ) async {
      final a = draftOf(oneField), b = draftOf(otherFields);
      final slow = Completer<Map<String, String>>();
      await pushPage(
        tester,
        (_) => ListView(
          children: [
            CaneyForm(model: a, onSave: (_) => const {}),
            CaneyForm(model: b, onSave: (_) => slow.future),
          ],
        ),
      );
      await tester.enterText(field('name'), 'x');
      await tester.tap(find.text('Save').last);
      await tester.pump();
      AppExitResponse? said;
      if (window) {
        unawaited(tester.binding.handleRequestAppExit().then((a) => said = a));
        await tester.pumpAndSettle();
      } else {
        await back(tester);
      }
      expect(find.text('Still saving'), findsOneWidget);
      expect(asking, isFalse);
      if (window) {
        // Its answer takes the question; the other change holds the window.
        slow.complete(const {});
        await tester.pumpAndSettle();
        expect(find.text('Still saving'), findsNothing);
        expect(said, AppExitResponse.cancel);
      } else {
        await answer(tester, 'Leave');
        expect(asking, isFalse);
        expect(find.text('Go'), findsOneWidget);
        slow.complete(const {});
      }
    });
  }

  testWidgets('a window with nothing changed closes', (tester) async {
    final model = draftOf(oneField);
    await openDialog(tester, model, onSave: (_) => const {});
    expect(await tester.binding.handleRequestAppExit(), AppExitResponse.exit);
  });
}
