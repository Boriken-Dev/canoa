import 'package:caney/appearance.dart';
import 'package:caney/shell.dart';
import 'package:caney_forms/caney_forms.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

const oneField = {
  'type': 'object',
  'properties': {
    'name': {'type': 'string', 'title': 'Name'},
    'on': {'type': 'boolean', 'title': 'On'},
  },
};

const otherFields = {
  'type': 'object',
  'properties': {
    'first': {'type': 'string', 'title': 'First'},
    'second': {'type': 'string', 'title': 'Second'},
  },
};

final manyFields = {
  'type': 'object',
  'properties': {
    for (var i = 0; i < 25; i++) 'f$i': {'type': 'string', 'title': 'F$i'},
  },
};

FormModel draftOf(
  Map<String, Object?> schema, {
  Map<String, Object?>? form,
  Map<String, Object?>? value,
  List<String> held = const [],
}) {
  final model = FormModel(schema: schema, form: form, value: value, held: held);
  addTearDown(model.dispose);
  return model;
}

bool get asking => find.text('Discard changes?').evaluate().isNotEmpty;

/// [body] on a page pushed over another, which says `Go`.
Future<void> pushPage(
  WidgetTester tester,
  WidgetBuilder body, {
  bool tv = false,
  String language = 'en',
  ShellNotices? notices,
}) async {
  await tester.pumpWidget(
    MaterialApp(
      theme: BasicLooks.paper.theme(Brightness.light),
      builder: (context, child) {
        Widget app = AppWordsScope(words: AppWords(language), child: child!);
        if (notices != null) {
          app = ShellNoticesScope(notices: notices, child: app);
        }
        return tv
            ? ShellReachScope(reach: const ShellReach.television(), child: app)
            : app;
      },
      home: Builder(
        builder: (context) => Scaffold(
          body: TextButton(
            onPressed: () => Navigator.of(context).push(
              MaterialPageRoute<void>(
                builder: (context) => Scaffold(body: body(context)),
              ),
            ),
            child: const Text('Go'),
          ),
        ),
      ),
    ),
  );
  await tester.tap(find.text('Go'));
  await tester.pumpAndSettle();
}

/// The system's Back.
Future<void> back(WidgetTester tester) async {
  await tester.binding.handlePopRoute();
  await tester.pumpAndSettle();
}

/// Presses [button] of the discard question, past the time it takes no press.
Future<void> answer(WidgetTester tester, String button) async {
  await tester.pump(const Duration(milliseconds: 600));
  await tester.tap(find.text(button));
  await tester.pumpAndSettle();
}

/// Whether the focus is in what [at] finds.
bool focusIn(Finder at) {
  final context = FocusManager.instance.primaryFocus?.context;
  if (context == null || at.evaluate().isEmpty) return false;
  final wanted = at.evaluate().single;
  var found = context == wanted;
  context.visitAncestorElements((element) {
    found = found || element == wanted;
    return !found;
  });
  return found;
}
