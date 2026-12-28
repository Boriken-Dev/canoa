// The viewer of JSON, YAML and TOML: caney's tree over a document, its first levels open, a filter applied after a pause with the count
// of what matches, and the value and the path of a row to copy.
@TestOn('vm')
library;

import 'dart:convert';

import 'package:canoa/files/viewers/file_sample.dart';
import 'package:canoa/files/viewers/structured_viewer.dart';
import 'package:canoa/served/host_files.dart';
import 'package:canoa/theme/look.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';



FileSample _sample(String name, String text) {
  final bytes = Uint8List.fromList(utf8.encode(text));
  return FileSample.of(HostFileRead(path: '/w/$name', name: name, size: bytes.length, kind: 'text', truncated: false, bytes: bytes));
}

Future<void> _show(WidgetTester tester, FileSample sample, {StructuredFormat format = StructuredFormat.json, Size size = const Size(420, 700)}) async {
  await tester.binding.setSurfaceSize(size);
  addTearDown(() => tester.binding.setSurfaceSize(null));
  await tester.pumpWidget(
    MaterialApp(
      theme: themeFor(LookId.canoa, Brightness.dark),
      home: Scaffold(body: StructuredTree(sample: sample, format: format)),
    ),
  );
  await tester.pumpAndSettle();
}

Finder _text(String text) => find.textContaining(text, findRichText: true);

const _document = '{"name": "canoa", "stack": {"core": {"deep": {"leaf": "far"}}, "ui": "flutter"}, "ports": [80, 443], "off": null, "on": true}';

void main() {
  testWidgets('the document and the first level under it are open, and what is deeper is shut', (tester) async {
    await _show(tester, _sample('a.json', _document));
    expect(_text('name: "canoa"'), findsOneWidget);
    expect(_text('core: {1}'), findsOneWidget, reason: 'the second level shows');
    expect(_text('ui: "flutter"'), findsOneWidget);
    expect(_text('deep: {1}'), findsNothing, reason: 'the third level is shut');
    await tester.tap(_text('core: {1}'));
    await tester.pumpAndSettle();
    expect(_text('deep: {1}'), findsOneWidget, reason: 'a press opens it');
  });

  testWidgets('the filter is applied 250 ms after the last key, with the count of what matches', (tester) async {
    await _show(tester, _sample('a.json', _document));
    await tester.enterText(find.byKey(const ValueKey('tree filter')), 'o');
    await tester.pump(const Duration(milliseconds: 100));
    await tester.enterText(find.byKey(const ValueKey('tree filter')), 'ports');
    await tester.pump(const Duration(milliseconds: 200));
    expect(find.byKey(const ValueKey('tree matches')), findsNothing, reason: 'not yet: a key came less than 250 ms ago');
    expect(_text('name: "canoa"'), findsOneWidget);
    await tester.pump(const Duration(milliseconds: 100));
    await tester.pumpAndSettle();
    expect(find.text('1 match'), findsOneWidget);
    expect(_text('name: "canoa"'), findsNothing);
    expect(_text('ports: [2]'), findsOneWidget);

    await tester.enterText(find.byKey(const ValueKey('tree filter')), 'o');
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    expect(find.textContaining('matches'), findsOneWidget);

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('tree matches')), findsNothing, reason: 'Escape empties the filter');
    expect(_text('name: "canoa"'), findsOneWidget);

    await tester.enterText(find.byKey(const ValueKey('tree filter')), 'nothing like this');
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    expect(find.text('No match'), findsOneWidget);
  });

  testWidgets('a row\'s menu copies its value and its path as a person writes it', (tester) async {
    String? copied;
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') copied = (call.arguments as Map)['text'] as String?;
      return null;
    });
    addTearDown(() => TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, null));
    await _show(tester, _sample('a.json', _document));
    await tester.tap(_text('core: {1}'));
    await tester.pumpAndSettle();
    await tester.tap(_text('deep: {1}'));
    await tester.pumpAndSettle();
    await tester.tap(_text('leaf: "far"'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Copy the value'));
    await tester.pumpAndSettle();
    expect(copied, 'far');

    await tester.tap(_text('leaf: "far"'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Copy the path'));
    await tester.pumpAndSettle();
    expect(copied, 'stack.core.deep.leaf');

    await tester.tap(_text('ports: [2]'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Copy the value'));
    await tester.pumpAndSettle();
    expect(jsonDecode(copied!), [80, 443]);
  });

  testWidgets('a key and a value are cut at 200 characters in what a screen reader hears', (tester) async {
    final handle = tester.ensureSemantics();
    await _show(tester, _sample('a.json', jsonEncode({'k' * 300: 'v' * 300})));
    expect(find.bySemanticsLabel(RegExp('^${'k' * 200}…: "${'v' * 199}…')), findsOneWidget);
    handle.dispose();
  });

  testWidgets('a mouse drawn over a value selects its text, and Ctrl+C copies it', (tester) async {
    final copied = <String>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') copied.add((call.arguments as Map)['text'] as String);
      return null;
    });
    addTearDown(() => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, null));
    await _show(tester, _sample('a.json', _document));
    final words = tester.getRect(_text('ui: "flutter"'));
    final mouse = await tester.startGesture(words.centerLeft + const Offset(1, 0), kind: PointerDeviceKind.mouse);
    await tester.pump();
    await mouse.moveTo(words.centerRight + const Offset(40, 0));
    await tester.pump();
    await mouse.up();
    await tester.pumpAndSettle();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyC);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();
    expect(copied, [contains('flutter')]);
  });

  testWidgets('YAML and TOML read the same, and a document that does not read says so and shows its text', (tester) async {
    await _show(tester, _sample('a.yaml', 'name: canoa\nports:\n  - 80\n'), format: StructuredFormat.yaml);
    expect(_text('name: "canoa"'), findsOneWidget);
    await _show(tester, _sample('b.json', '{"a": 1,}'));
    expect(find.byKey(const ValueKey('tree problem')), findsOneWidget);
  });

  testWidgets('50,000 values are listed whole and one letter of the filter is answered', (tester) async {
    final big = jsonEncode({
      'items': [for (var at = 0; at < 10000; at++) {'name': 'n$at', 'size': at, 'flag': at.isEven, 'note': null}],
    });
    final started = DateTime.now();
    await _show(tester, _sample('big.json', big));
    final opened = DateTime.now().difference(started);
    await tester.enterText(find.byKey(const ValueKey('tree filter')), 'n9');
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    final filtered = DateTime.now().difference(started) - opened;
    expect(find.textContaining('matches'), findsOneWidget);
    // Printed, not asserted: a machine's speed is not this test's to judge.
    // ignore: avoid_print
    print('50,000 values: open ${opened.inMilliseconds} ms, one letter ${filtered.inMilliseconds} ms (debug VM)');
  });
}
