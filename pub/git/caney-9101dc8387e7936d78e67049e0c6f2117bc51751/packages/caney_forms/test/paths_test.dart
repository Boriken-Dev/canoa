// The buttons that choose a path.

import 'dart:async';

import 'package:caney/testing.dart';
import 'package:caney_forms/caney_forms.dart';
import 'package:file_selector_platform_interface/file_selector_platform_interface.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'form_test.dart' show field;
import 'support.dart';

const _paths = {
  'type': 'object',
  'properties': {
    'name': {'type': 'string'},
    'file': {'type': 'string', 'format': 'file-path'},
    'output': {'type': 'string', 'format': 'new-file-path'},
    'folder': {'type': 'string', 'format': 'folder-path'},
  },
};

void main() {
  testWidgets('no system path button where the choosers give no path', (
    tester,
  ) async {
    final files = TestDesktopFiles(pickersGivePaths: false);
    addTearDown(files.dispose);
    final model = draftOf(_paths);
    await pushPage(
      tester,
      (_) => ListView(children: [CaneyForm(model: model)]),
    );
    expect(field('file'), findsOneWidget);
    expect(find.byType(IconButton), findsNothing);
    expect(find.text('Type the path.'), findsNWidgets(3));
    // The app's own folders are offered all the same.
    await back(tester);
    await pushPage(
      tester,
      (_) => ListView(
        children: [
          CaneyForm(model: model, folders: const ['/library']),
        ],
      ),
    );
    expect(find.byType(IconButton), findsOneWidget);
    expect(find.byKey(const Key('form-pick-folder')), findsOneWidget);
    expect(find.text('Type the path.'), findsNWidgets(2));
  });

  testWidgets('a chosen path survives typing in another field', (tester) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.linux;
    addTearDown(() => debugDefaultTargetPlatformOverride = null);
    final before = FileSelectorPlatform.instance;
    final slow = _SlowFolderPicker();
    FileSelectorPlatform.instance = slow;
    addTearDown(() => FileSelectorPlatform.instance = before);
    final model = draftOf(_paths);
    await pushPage(
      tester,
      (_) => ListView(
        children: [CaneyForm(model: model, onSave: (_) => const {})],
      ),
    );
    await tester.tap(find.byKey(const Key('form-pick-folder')));
    await tester.pump();
    await tester.tap(find.byKey(const Key('form-pick-folder')));
    await tester.pump();
    expect(slow.calls, 1);
    await tester.enterText(field('name'), 'meanwhile');
    slow.answer.complete('/chosen');
    await tester.pumpAndSettle();
    debugDefaultTargetPlatformOverride = null;
    expect(model.read('folder'), '/chosen');
  });

  testWidgets('narrow, 200% and right to left, the folder list fits', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(320, 480);
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    final model = draftOf(const {
      'type': 'object',
      'required': ['folder'],
      'properties': {
        'folder': {
          'type': 'string',
          'format': 'folder-path',
          'title': 'A folder with a long title',
        },
      },
    });
    await pushPage(
      tester,
      language: 'es',
      (_) => Directionality(
        textDirection: TextDirection.rtl,
        child: ListView(
          children: [
            CaneyForm(
              model: model,
              localPathPickers: false,
              folders: const ['/a/very/long/path/to/a/library/of/things'],
              onSave: (_) => const {},
            ),
          ],
        ),
      ),
    );
    await tester.tap(find.byKey(const Key('form-pick-folder')));
    await tester.pumpAndSettle();
    await tester.tap(find.textContaining('/a/very'));
    await tester.pumpAndSettle();
    expect(model.read('folder'), startsWith('/a/very'));
    expect(tester.takeException(), isNull);
  });
}

class _SlowFolderPicker extends FileSelectorPlatform {
  final answer = Completer<String?>();
  int calls = 0;

  @override
  Future<String?> getDirectoryPathWithOptions(FileDialogOptions options) {
    calls++;
    return answer.future;
  }
}
