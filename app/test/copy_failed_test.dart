// A copy the platform refused is said in a notice, where the text was believed copied before: nothing says "copied" over it, and a
// copy that worked says what the call asked.
@TestOn('vm')
library;

import 'package:canoa/copy_notice.dart';
import 'package:canoa/l10n/app_text.dart';
import 'package:canoa/shell/window_notices.dart';
import 'package:canoa/theme/look.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

Future<void> _app(WidgetTester tester, {String? language, required String text, String? done, required void Function(bool) got}) =>
    tester.pumpWidget(MaterialApp(
      debugShowCheckedModeBanner: false,
      theme: themeFor(LookId.canoa, Brightness.dark),
      builder: (context, home) => AppTextHost(language: language, child: WindowNotices(child: home!)),
      home: Scaffold(
        body: Builder(builder: (context) => TextButton(onPressed: () async => got(await copyWithNotice(context, text, done: done)), child: const Text('copy'))),
      ),
    ));

void _clipboard(WidgetTester tester, {required bool works, required List<String> copied}) {
  tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
    if (call.method != 'Clipboard.setData') return null;
    if (!works) throw PlatformException(code: 'unavailable');
    copied.add((call.arguments as Map)['text'] as String);
    return null;
  });
  addTearDown(() => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, null));
}

void main() {
  testWidgets('refused: said in words, once, and nothing says it was copied', (tester) async {
    _clipboard(tester, works: false, copied: []);
    bool? result;
    await _app(tester, text: 'abc', done: 'Address copied', got: (v) => result = v);
    await tester.tap(find.text('copy'));
    await tester.pump();
    await tester.pump();
    expect(result, isFalse);
    expect(find.text('The text could not be copied. Select it and copy it with the keyboard.'), findsOneWidget);
    expect(find.text('Address copied'), findsNothing);
  });

  testWidgets('refused, in Spanish', (tester) async {
    _clipboard(tester, works: false, copied: []);
    await _app(tester, language: 'es', text: 'abc', got: (_) {});
    await tester.tap(find.text('copy'));
    await tester.pump();
    await tester.pump();
    expect(find.text('No se pudo copiar el texto. Selecciónalo y cópialo con el teclado.'), findsOneWidget);
  });

  testWidgets('taken: on the clipboard, with the notice the call asked and no complaint', (tester) async {
    final copied = <String>[];
    _clipboard(tester, works: true, copied: copied);
    bool? result;
    await _app(tester, text: 'abc', done: 'Address copied', got: (v) => result = v);
    await tester.tap(find.text('copy'));
    await tester.pump();
    await tester.pump();
    expect(result, isTrue);
    expect(copied, ['abc']);
    expect(find.text('Address copied'), findsOneWidget);
    expect(find.textContaining('could not be copied'), findsNothing);
  });
}
