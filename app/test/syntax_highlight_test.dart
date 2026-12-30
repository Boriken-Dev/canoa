// Syntax highlighting: the lines lexed as they are asked for, and the three places a conversation shows code (a message's code block, an edit's diff, a tool's
// output), in the light and the dark look, with the colours taken from the look.
@TestOn('vm')
library;

import 'dart:io';

import 'package:caney/code.dart' show CodeKind, codeColours, languageForInfo;
import 'package:canoa/highlight/highlighted.dart';
import 'package:canoa/theme/look.dart';
import 'package:coqui_acp_chat/coqui_acp_chat.dart';
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/store_fixtures.dart' show PlatformTolerant;

const _rust = 'fn main() {\n    let x = 42; // answer\n    println!("hi {x}");\n}';

Widget _scene(Widget child, Brightness brightness, {ThemeData? over}) => MaterialApp(
  debugShowCheckedModeBanner: false,
  theme: over ?? canoaLook.theme(brightness),
  home: Scaffold(body: Padding(padding: const EdgeInsets.all(16), child: SingleChildScrollView(child: child))),
);

/// The colour the first piece of text [text] is drawn in, or null when none is.
Color? _colorOf(WidgetTester tester, String text) {
  Color? found;
  for (final rich in tester.widgetList<RichText>(find.byType(RichText))) {
    rich.text.visitChildren((span) {
      if (span is TextSpan && span.text == text && found == null) {
        found = span.style?.color;
        return false;
      }
      return true;
    });
  }
  return found;
}

Future<ChatLook> _look(WidgetTester tester) async => Theme.of(tester.element(find.byType(Scaffold))).extension<ChatLook>()!;

void main() {
  setUpAll(() => goldenFileComparator = PlatformTolerant(Uri.file('${Directory.current.path}/test/syntax_highlight_test.dart')));

  group('the lines of a long file', () {
    test('lexes only the lines asked for, from a checkpoint, and not at all past the limit', () {
      final lines = [for (var i = 0; i < 200000; i++) i % 50 == 0 ? '/* block $i' : 'let x$i = $i; */'];
      final lexed = HighlightedLines(lines, languageForInfo('rust'));
      lexed.spansAt(10);
      expect(lexed.lexed, lessThan(100), reason: 'a line near the top costs its own block');
      lexed.spansAt(150000);
      expect(lexed.lexed, lessThan(200000 + 100), reason: 'reaching a far line lexes up to it once');
      final before = lexed.lexed;
      lexed.spansAt(150001);
      expect(lexed.lexed - before, lessThan(70), reason: 'the next line costs one checkpoint block at most');

      final capped = HighlightedLines(['let x = 1;'], languageForInfo('rust'), maxChars: 5);
      expect(capped.highlighted, isFalse);
      expect(capped.spansAt(0), isEmpty);
      expect(HighlightedLines(['x'], null).highlighted, isFalse);
    });
  });

  group('a code block', () {
    test('reuses the same code-colouring callback from build to build', () {
      expect(identical(markdownCode, codeColours()), isTrue);
    });

    const message = 'Here:\n\n```rust\n$_rust\n```\n\nand\n\n```\n{"a": 1}\n```\n\n```text\nfn nothing\n```\n';

    for (final brightness in Brightness.values) {
      testWidgets('is coloured from the ${brightness.name} look', (tester) async {
        await tester.pumpWidget(_scene(AgentMarkdown(text: message, code: markdownCode), brightness));
        final look = await _look(tester);
        expect(_colorOf(tester, 'fn'), look.accent, reason: 'a keyword is the accent');
        expect(_colorOf(tester, '42'), look.warning, reason: 'a number is the warning colour');
        expect(_colorOf(tester, '"hi {x}"'), look.success, reason: 'a string is the success colour');
        expect(_colorOf(tester, '// answer'), look.muted, reason: 'a comment is the quiet colour');
        expect(_colorOf(tester, '1'), look.warning, reason: 'a block with no language is read by what it looks like (JSON)');
        expect(find.text('fn nothing', findRichText: true), findsOneWidget, reason: 'a language nothing knows is plain, in one piece');
      });
    }

    testWidgets('takes different colours in the light and the dark look', (tester) async {
      await tester.pumpWidget(_scene(AgentMarkdown(text: '```rust\n$_rust\n```', code: markdownCode), Brightness.dark));
      final dark = _colorOf(tester, 'fn');
      await tester.pumpWidget(_scene(AgentMarkdown(text: '```rust\n$_rust\n```', code: markdownCode), Brightness.light));
      await tester.pumpAndSettle();
      expect(_colorOf(tester, 'fn'), isNot(dark));
    });

    testWidgets('takes custom colours, and is plain past maxChars', (tester) async {
      const mine = Color(0xFF123456);
      await tester.pumpWidget(_scene(AgentMarkdown(text: '```rust\n$_rust\n```', code: codeColours(colors: const {CodeKind.keyword: mine})), Brightness.dark));
      expect(_colorOf(tester, 'fn'), mine);

      await tester.pumpWidget(_scene(AgentMarkdown(text: '```rust\n$_rust\n```', code: codeColours(maxChars: 10)), Brightness.dark));
      await tester.pump();
      expect(find.text(_rust, findRichText: true), findsOneWidget);
    });

    testWidgets('copies the code, not its colours', (tester) async {
      String? copied;
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
        if (call.method == 'Clipboard.setData') copied = (call.arguments as Map)['text'] as String?;
        return null;
      });
      addTearDown(() => TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, null));
      await tester.pumpWidget(_scene(AgentMarkdown(text: '```rust\n$_rust\n```', code: markdownCode), Brightness.dark));
      await tester.tap(find.byTooltip('Copy the code'));
      await tester.pump();
      expect(copied, _rust);
      await tester.pump(const Duration(seconds: 3));
    });

    for (final (label, size) in [('desktop', const Size(900, 700)), ('phone', const Size(390, 780))]) {
      for (final brightness in Brightness.values) {
        testWidgets('as drawn at $label width, ${brightness.name}', (tester) async {
          await tester.binding.setSurfaceSize(size);
          addTearDown(() => tester.binding.setSurfaceSize(null));
          await tester.pumpWidget(_scene(AgentMarkdown(text: message, code: markdownCode), brightness));
          await expectLater(find.byType(Scaffold), matchesGoldenFile('goldens/syntax_code_${label}_${brightness.name}.png'));
        });
      }
    }
  });

  group('an edit and a tool\'s output', () {
    final tool = ToolCall('t1')
      ..apply({
        'toolCallId': 't1',
        'title': 'Edit src/calc.rs',
        'kind': 'edit',
        'status': 'completed',
        'locations': [{'path': 'src/calc.rs', 'line': 1}],
        'content': [
          {'type': 'diff', 'path': 'src/calc.rs', 'oldText': 'fn add(a: i32, b: i32) -> i32 {\n    a - b\n}\n', 'newText': 'fn add(a: i32, b: i32) -> i32 {\n    a + b // sum\n}\n'},
          {'type': 'content', 'content': {'type': 'text', 'text': 'pub fn add() -> u8 {\n    "text"\n}'}},
        ],
      }, const ChatLimits());

    Widget blocks(ToolCall call) => ChatScope(
      renderers: highlightRenderers,
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [for (final block in call.blocks) ToolBlockView(tool: call, block: block)]),
    );

    Widget transcript(Brightness b) => _scene(blocks(tool), b);

    for (final brightness in Brightness.values) {
      testWidgets('colour the diff and the output from the ${brightness.name} look', (tester) async {
        await tester.pumpWidget(transcript(brightness));
        await tester.pumpAndSettle();
        final look = await _look(tester);
        expect(find.byType(HighlightedDiffView), findsOneWidget);
        expect(find.byType(CodeOutput), findsOneWidget);
        expect(_colorOf(tester, 'fn'), look.accent);
        expect(_colorOf(tester, '// sum'), look.muted);
        expect(_colorOf(tester, '"text"'), look.success);
      });
    }

    testWidgets('are left to the package when the file has no known language and the text looks like nothing', (tester) async {
      final plain = ToolCall('t2')
        ..apply({
          'toolCallId': 't2',
          'title': 'Read notes.xyz',
          'kind': 'read',
          'status': 'completed',
          'locations': [{'path': 'notes.xyz'}],
          'content': [
            {'type': 'diff', 'path': 'notes.xyz', 'oldText': 'a\n', 'newText': 'b\n'},
            {'type': 'content', 'content': {'type': 'text', 'text': 'some words'}},
          ],
        }, const ChatLimits());
      await tester.pumpWidget(_scene(blocks(plain), Brightness.dark));
      await tester.pumpAndSettle();
      expect(find.byType(HighlightedDiffView), findsNothing);
      expect(find.byType(CodeOutput), findsNothing);
      expect(find.byType(DiffView), findsOneWidget);
      expect(find.byType(CodeBox), findsOneWidget);
    });

    test('a patch is read by the file its header names', () {
      expect(languageOfPatch('--- a/x.py\n+++ b/x.py\n@@ -1 +1 @@\n-a\n+b\n')?.id, 'python');
      expect(languageOfPatch('--- a/x\n+++ b/x\n@@ -1 +1 @@\n'), isNull);
    });

    for (final (label, size) in [('desktop', const Size(900, 700)), ('phone', const Size(390, 780))]) {
      for (final brightness in Brightness.values) {
        testWidgets('as drawn at $label width, ${brightness.name}', (tester) async {
          await tester.binding.setSurfaceSize(size);
          addTearDown(() => tester.binding.setSurfaceSize(null));
          await tester.pumpWidget(transcript(brightness));
          await tester.pumpAndSettle();
          await expectLater(find.byType(Scaffold), matchesGoldenFile('goldens/syntax_tool_${label}_${brightness.name}.png'));
        });
      }
    }
  });
}
