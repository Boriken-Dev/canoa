import 'package:caney/appearance.dart';
import 'package:caney/shell.dart';
import 'package:caney/testing.dart';
import 'package:caney_forms/caney_forms.dart';
import 'package:file_selector_platform_interface/file_selector_platform_interface.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

const schema = {
  'type': 'object',
  'properties': {
    'name': {'type': 'string', 'title': 'Name'},
    'folder': {'type': 'string', 'format': 'folder-path'},
    'file': {'type': 'string', 'format': 'file-path'},
    'output': {'type': 'string', 'format': 'new-file-path'},
    'password': {'type': 'string', 'format': 'new-password'},
  },
};

void main() {
  testWidgets('look and language apply to a draft already in use', (
    tester,
  ) async {
    final model = FormModel(schema: schema);
    addTearDown(model.dispose);
    final settings = ValueNotifier((Brightness.light, 'en'));
    addTearDown(settings.dispose);
    await tester.pumpWidget(
      ValueListenableBuilder(
        valueListenable: settings,
        builder: (context, setting, _) => MaterialApp(
          theme: BasicLooks.paper.theme(setting.$1),
          home: AppWordsScope(
            words: AppWords(setting.$2),
            child: Directionality(
              textDirection: TextDirection.rtl,
              child: Scaffold(
                body: ListView(
                  children: [
                    CaneyForm(
                      model: model,
                      folders: const ['/library'],
                      localPathPickers: false,
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byTooltip('Choose a folder'), findsOneWidget);
    await tester.enterText(field('name'), 'Draft');
    settings.value = (Brightness.dark, 'es-PR');
    await tester.pumpAndSettle();
    expect(find.byTooltip('Elegir una carpeta'), findsOneWidget);
    expect(model.read('name'), 'Draft');
    final context = tester.element(field('name'));
    final theme = Theme.of(context);
    final look = LookTokens.of(context);
    final border =
        theme.inputDecorationTheme.focusedBorder! as OutlineInputBorder;
    expect(theme.brightness, Brightness.dark);
    expect(theme.visualDensity, look.density);
    expect(border.borderRadius, BorderRadius.circular(look.controlRadius));
    expect(Directionality.of(context), TextDirection.rtl);
  });

  testWidgets('a TV starts on a resting field and offers its own folders', (
    tester,
  ) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.android;
    addTearDown(() => debugDefaultTargetPlatformOverride = null);
    final files = TestDesktopFiles(pickersGivePaths: false);
    addTearDown(files.dispose);
    final model = FormModel(schema: schema);
    addTearDown(model.dispose);
    await tester.pumpWidget(
      MaterialApp(
        builder: (context, child) => ShellReachScope(
          reach: const ShellReach.television(),
          child: child!,
        ),
        home: AppWordsScope(
          words: AppWords('es-PR'),
          child: Scaffold(
            body: ListView(
              children: [
                CaneyForm(model: model, folders: const ['/library']),
              ],
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final first = find.descendant(
      of: field('name'),
      matching: find.byType(EditableText),
    );
    expect(
      tester.widget<EditableText>(first).focusNode.hasPrimaryFocus,
      isTrue,
    );
    expect(tester.testTextInput.isVisible, isFalse);
    expect(find.byKey(const Key('form-pick-file')), findsNothing);
    final chooser = find.byTooltip('Elegir una carpeta');
    expect(chooser, findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.select);
    await tester.pumpAndSettle();
    expect(find.text('/library'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.select);
    await tester.pumpAndSettle();
    expect(model.read('folder'), '/library');
  });

  testWidgets('native paths distinguish a choice, cancellation and refusal', (
    tester,
  ) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.linux;
    addTearDown(() => debugDefaultTargetPlatformOverride = null);
    final before = FileSelectorPlatform.instance;
    final pickers = _FileSelector();
    FileSelectorPlatform.instance = pickers;
    addTearDown(() => FileSelectorPlatform.instance = before);
    final model = FormModel(schema: schema);
    addTearDown(model.dispose);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: ListView(children: [CaneyForm(model: model)]),
        ),
      ),
    );
    await tester.pumpAndSettle();
    Future<void> pick(String field) async {
      final button = find.byKey(Key('form-pick-$field'));
      await tester.ensureVisible(button);
      await tester.tap(button);
      await tester.pumpAndSettle();
    }

    await pick('file');
    await pick('output');
    await tester.tap(find.text('A new file'));
    await tester.pumpAndSettle();
    await pick('folder');
    expect(model.read('file'), '/library/one.txt');
    expect(model.read('output'), '/library/two.txt');
    expect(model.read('folder'), '/library');
    pickers.folder = null;
    await pick('folder');
    expect(model.read('folder'), '/library');
    expect(find.text('The chooser could not give a path.'), findsNothing);
    pickers.refuseFolder = true;
    await pick('folder');
    expect(model.read('folder'), '/library');
    expect(find.text('The chooser could not give a path.'), findsOneWidget);
  });

  testWidgets('Back and Escape share one discard question', (tester) async {
    final model = FormModel(schema: schema);
    addTearDown(model.dispose);
    await openDialog(tester, model, onSave: (_) => const {});
    await tester.enterText(field('name'), 'Draft');
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.text('Discard changes?'), findsOneWidget);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(find.text('Discard changes?'), findsNothing);
    expect(model.read('name'), 'Draft');
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(find.text('Discard changes?'), findsOneWidget);
    await tester.pump(const Duration(milliseconds: 500));
    await tester.tap(find.text('Discard'));
    await tester.pumpAndSettle();
    expect(find.text('Edit record'), findsNothing);
  });

  testWidgets('a remote reaches Save and a refusal focuses its field', (
    tester,
  ) async {
    final model = FormModel(
      schema: {
        'type': 'object',
        'properties': {
          'name': {'type': 'string'},
        },
      },
    );
    addTearDown(model.dispose);
    var calls = 0;
    await openDialog(
      tester,
      model,
      arrows: true,
      onSave: (_) => ++calls == 1 ? {'name': 'Already used'} : {},
    );
    expect(tester.testTextInput.isVisible, isFalse);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.select);
    for (var frame = 0; frame < 10; frame++) {
      await tester.pump(const Duration(milliseconds: 40));
    }
    expect(calls, 1);
    expect(find.text('Already used'), findsOneWidget);
    final input = tester.widget<EditableText>(find.byType(EditableText));
    expect(input.focusNode.hasPrimaryFocus, isTrue);
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(calls, 2);
    expect(find.text('Edit record'), findsNothing);
  });

  testWidgets('copying a revealed password is private and expires', (
    tester,
  ) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.windows;
    addTearDown(() => debugDefaultTargetPlatformOverride = null);
    final files = TestDesktopFiles();
    addTearDown(files.dispose);
    final model = FormModel(schema: schema);
    addTearDown(model.dispose);
    await openDialog(tester, model, onSave: (_) => const {});
    await tester.ensureVisible(field('password'));
    await tester.enterText(field('password'), 'sample secret');
    await tester.tap(find.byTooltip('Show').first);
    await tester.pumpAndSettle();
    await tester.tap(field('password'));
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyA);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyC);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pump();
    expect(files.written?.isPrivate, isTrue);
    await tester.pump(const Duration(seconds: 31));
    expect(files.written, isNull);
  });

  testWidgets('a pushed page guards Back and Escape until saved', (
    tester,
  ) async {
    final model = FormModel(
      schema: {
        'type': 'object',
        'properties': {
          'name': {'type': 'string', 'title': 'Name'},
        },
      },
    );
    addTearDown(model.dispose);
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => Scaffold(
            body: FilledButton(
              onPressed: () => Navigator.of(context).push(
                MaterialPageRoute<void>(
                  builder: (_) => Scaffold(
                    body: ListView(
                      children: [
                        CaneyForm(model: model, onSave: (_) => const {}),
                      ],
                    ),
                  ),
                ),
              ),
              child: const Text('Edit page'),
            ),
          ),
        ),
      ),
    );
    // Clean leave asks nothing.
    await tester.tap(find.text('Edit page'));
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.text('Edit page'), findsOneWidget);

    // Editing asks once, and saving clears the dirty mark.
    await tester.tap(find.text('Edit page'));
    await tester.pumpAndSettle();
    await tester.enterText(field('name'), 'Changed');
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.text('Discard changes?'), findsOneWidget);
    final discardButton = tester.widget<FilledButton>(
      find.ancestor(
        of: find.text('Discard'),
        matching: find.byType(FilledButton),
      ),
    );
    expect(
      discardButton.style?.backgroundColor?.resolve(const {}),
      LookTokens.of(tester.element(find.text('Discard'))).danger,
    );
    // HeldBack ignores an immediate tap on Discard.
    await tester.tap(find.text('Discard'), warnIfMissed: false);
    await tester.pump();
    expect(find.text('Discard changes?'), findsOneWidget);
    await tester.tap(find.text('Keep editing'));
    await tester.pumpAndSettle();
    expect(find.text('Discard changes?'), findsNothing);

    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(find.text('Edit page'), findsOneWidget);
  });

  testWidgets('save reports pending add-box and required errors together', (
    tester,
  ) async {
    final model = FormModel(
      schema: {
        'type': 'object',
        'required': ['name'],
        'properties': {
          'name': {'type': 'string', 'title': 'Name'},
          'ports': {
            'type': 'array',
            'title': 'Ports',
            'items': {'type': 'integer'},
          },
        },
      },
    );
    addTearDown(model.dispose);
    var saved = 0;
    await openDialog(
      tester,
      model,
      onSave: (_) {
        saved++;
        return const {};
      },
    );
    await tester.enterText(find.byKey(const Key('form-add-ports')), 'oops');
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(saved, 0);
    expect(find.text('This is needed.'), findsOneWidget);
    expect(find.text('A whole number, please.'), findsOneWidget);
  });

  testWidgets('server errors on hidden or unknown paths still show', (
    tester,
  ) async {
    final model = FormModel(
      schema: {
        'type': 'object',
        'properties': {
          'mode': {
            'type': 'string',
            'enum': ['a', 'b'],
            'default': 'a',
          },
          'hidden': {'type': 'string', 'title': 'Hidden'},
        },
      },
      form: {
        'fields': {
          'hidden': {
            'visibleWhen': {'field': 'mode', 'equals': 'b'},
          },
        },
      },
    );
    addTearDown(model.dispose);
    await openDialog(
      tester,
      model,
      onSave: (_) => const {
        '': 'Whole form rejected',
        'hidden': 'Hidden field rejected',
      },
    );
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    // Both are said at the top, in one text.
    expect(find.textContaining('Whole form rejected'), findsOneWidget);
    expect(find.textContaining('Hidden field rejected'), findsOneWidget);
  });

  testWidgets('non-native picker uses form-pick key and skips choice fields', (
    tester,
  ) async {
    final model = FormModel(
      schema: {
        'type': 'object',
        'properties': {
          'folder': {'type': 'string', 'format': 'folder-path'},
          'preset': {
            'type': 'string',
            'format': 'folder-path',
            'enum': ['/one', '/two'],
          },
        },
      },
    );
    addTearDown(model.dispose);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: ListView(
            children: [
              CaneyForm(
                model: model,
                folders: const ['/library'],
                localPathPickers: false,
              ),
            ],
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('form-pick-folder')), findsOneWidget);
    expect(find.byKey(const Key('form-pick-preset')), findsNothing);
    await tester.tap(find.byKey(const Key('form-pick-folder')));
    await tester.pumpAndSettle();
    expect(find.text('Close'), findsOneWidget);
    await tester.tap(find.text('Close'));
    await tester.pumpAndSettle();
    expect(model.holds('folder'), isFalse);
  });

  testWidgets('a refused copy without notices is said under the field', (
    tester,
  ) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.android;
    final model = FormModel(schema: schema);
    addTearDown(model.dispose);
    await openDialog(tester, model, onSave: (_) => const {});
    await tester.ensureVisible(field('password'));
    await tester.enterText(field('password'), 'sample secret');
    await tester.tap(find.byTooltip('Show').first);
    await tester.pumpAndSettle();
    await tester.tap(field('password'));
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyA);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyX);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();
    final said = find.text('The secret could not be copied.');
    expect(said, findsOneWidget);
    expect(
      tester.getTopLeft(said).dy,
      greaterThan(tester.getTopLeft(field('password')).dy),
    );
    expect(model.read('password'), 'sample secret');
    debugDefaultTargetPlatformOverride = null;
  });

  testWidgets('a refused secret copy reports through notices and keeps text', (
    tester,
  ) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.android;
    addTearDown(() => debugDefaultTargetPlatformOverride = null);
    final notices = ShellNotices();
    addTearDown(notices.dispose);
    final model = FormModel(schema: schema);
    addTearDown(model.dispose);
    await tester.pumpWidget(
      MaterialApp(
        home: ShellNoticesScope(
          notices: notices,
          child: Scaffold(
            body: ListView(
              children: [CaneyForm(model: model, localPathPickers: false)],
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.ensureVisible(field('password'));
    await tester.enterText(field('password'), 'sample secret');
    await tester.tap(find.byTooltip('Show').first);
    await tester.pumpAndSettle();
    await tester.tap(field('password'));
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyA);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyX);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();
    expect(model.read('password'), 'sample secret');
    expect(notices.current?.text, 'The secret could not be copied.');
    expect(notices.current?.kind, NoticeKind.error);
  });

  testWidgets('Spanish localizes BigInt bounds too', (tester) async {
    final model = FormModel(
      schema: {
        'type': 'object',
        'properties': {
          'count': {'type': 'integer', 'minimum': 10},
        },
      },
    );
    addTearDown(model.dispose);
    await tester.pumpWidget(
      MaterialApp(
        home: AppWordsScope(
          words: AppWords('es'),
          child: Scaffold(
            body: ListView(children: [CaneyForm(model: model)]),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(
      model.words.invalid(
        model.field('count')!,
        FormRefusal.atLeast(BigInt.parse('9007199254740993')),
      ),
      'Escribe 9007199254740993 o más.',
    );
  });
}

Finder field(String path) => find.byKey(Key('form-field-$path'));

Future<void> openDialog(
  WidgetTester tester,
  FormModel model, {
  required FormSave onSave,
  bool arrows = false,
}) async {
  await tester.pumpWidget(
    MaterialApp(
      home: Builder(
        builder: (context) {
          final button = Scaffold(
            body: FilledButton(
              onPressed: () => showCaneyFormDialog(
                context,
                title: 'Edit record',
                builder: (_) => CaneyForm(
                  model: model,
                  onSave: onSave,
                  localPathPickers: false,
                ),
              ),
              child: const Text('Open'),
            ),
          );
          return button;
        },
      ),
      builder: (context, child) => arrows
          ? ShellReachScope(reach: const ShellReach.television(), child: child!)
          : child!,
    ),
  );
  await tester.tap(find.text('Open'));
  await tester.pumpAndSettle();
}

class _FileSelector extends FileSelectorPlatform {
  String? folder = '/library';
  bool refuseFolder = false;

  @override
  Future<XFile?> openFile({
    List<XTypeGroup>? acceptedTypeGroups,
    String? initialDirectory,
    String? confirmButtonText,
  }) async => XFile('/library/one.txt');

  @override
  Future<FileSaveLocation?> getSaveLocation({
    List<XTypeGroup>? acceptedTypeGroups,
    SaveDialogOptions options = const SaveDialogOptions(),
  }) async => const FileSaveLocation('/library/two.txt');

  @override
  Future<String?> getDirectoryPathWithOptions(FileDialogOptions options) async {
    if (refuseFolder) throw UnimplementedError();
    return folder;
  }
}
