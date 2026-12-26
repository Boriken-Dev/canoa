import 'package:caney/caney.dart';
import 'package:caney/testing.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:new_app/look.dart';
import 'package:new_app/main.dart';

/// What the app keeps, for one test.
class _Store implements SyncLayoutStore {
  _Store(this._kept, this._name);

  final Map<String, String> _kept;
  final String _name;

  @override
  String? readNow() => _kept[_name];

  @override
  Future<String?> read() async => readNow();

  @override
  Future<void> write(String text) async => _kept[_name] = text;
}

void main() {
  late Map<String, String> kept;
  setUp(() => kept = {});

  Future<void> start(
    WidgetTester tester, {
    double width = 1280,
    bool signIn = false,
  }) async {
    tester.view.physicalSize = Size(width, 800);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      WindowsHost.wrap(
        App(
          key: UniqueKey(),
          open: (name) => _Store(kept, name),
          signIn: signIn,
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  for (final width in [390.0, 1280.0]) {
    testWidgets('opens a task and says that it is done, $width wide', (
      tester,
    ) async {
      await start(tester, width: width);
      await tester.tap(find.text('Name the app'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Mark as done'));
      await tester.pump();
      expect(find.text('Name the app: done'), findsOneWidget);
    });
  }

  testWidgets('keeps the theme and the section for the next start', (
    tester,
  ) async {
    await start(tester);
    await tester.tap(find.text('Settings'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Dark'));
    await tester.pumpAndSettle();
    await start(tester);
    final page = tester.element(find.text('Theme').first);
    expect(Theme.of(page).brightness, Brightness.dark);
  });

  testWidgets('finds a section from the keyboard', (tester) async {
    await start(tester);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.control);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyK);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.control);
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'rep');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(find.text('No reports yet'), findsOneWidget);
  });

  testWidgets('asks who it is first, when it is to', (tester) async {
    await start(tester, signIn: true);
    await tester.enterText(find.byType(TextField).first, 'ana');
    await tester.enterText(find.byType(TextField).last, 'demo');
    await tester.pump();
    await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
    await tester.pumpAndSettle();
    expect(find.text('Name the app'), findsOneWidget);
  });

  test('every text can be read on its ground, light and dark', () {
    for (final brightness in Brightness.values) {
      expect(checkContrast(lookOf(brightness).extension<LookTokens>()!), []);
    }
  });
}
