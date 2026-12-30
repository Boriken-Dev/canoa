import 'package:canoa/chat/agent_events.dart';
import 'package:canoa/chat/file_links.dart';
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart';
import 'package:flutter/gestures.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('resolveFileLink and looksLikeFilePath distinguish paths from web links and prose', () {
    expect(resolveFileLink('src/calc.js', root: '/work/proj'), '/work/proj/src/calc.js');
    expect(resolveFileLink('src/calc.js:42:7', root: '/work/proj'), '/work/proj/src/calc.js');
    expect(resolveFileLink('lib/main.dart#L10-L20', root: 'C:\\work\\proj'), 'C:\\work\\proj\\lib\\main.dart');
    expect(resolveFileLink('https://example.org/src/calc.js', root: '/work/proj'), isNull);
    expect(resolveFileLink('mailto:ana@example.test', root: '/work/proj'), isNull);
    expect(resolveFileLink('#section', root: '/work/proj'), isNull);
    expect(looksLikeFilePath('app/lib/main.dart:12'), isTrue);
    expect(looksLikeFilePath('hello.txt'), isTrue);
    expect(looksLikeFilePath('addNumbers(a, b)'), isFalse);
    expect(looksLikeFilePath('https://example.org'), isFalse);
  });

  testWidgets('filePathRenderers opens files from Markdown links, inline code, tool cards, and diff headers', (tester) async {
    final opened = <String>[];
    String? copied;
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') {
        copied = (call.arguments as Map)['text'] as String?;
      }
      return null;
    });
    addTearDown(() => TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, null));

    final tool = ToolCall('t1')
      ..apply({
        'toolCallId': 't1',
        'title': 'Edit src/calc.js',
        'kind': 'edit',
        'status': 'failed',
        'locations': [{'path': 'src/calc.js', 'line': 12}],
        'content': [{'type': 'diff', 'path': 'src/calc.js', 'oldText': 'a - b\n', 'newText': 'a + b\n'}],
      }, const ChatLimits());

    final entries = [
      ChatEntry(
        MessageRole.agent,
        'See [calc link](src/calc.js:12), inline `lib/helper.dart`, and [docs](https://example.org/docs).',
        at: DateTime(2026, 11, 22, 10, 0),
      ),
      ChatEntry(
        MessageRole.tool,
        '',
        at: DateTime(2026, 11, 22, 10, 1),
        tool: tool,
      ),
    ];

    await tester.pumpWidget(MaterialApp(
      home: Scaffold(
        body: ChatTranscript(
          entries: entries,
          renderers: filePathRenderers(onOpenFile: opened.add, root: '/repo'),
        ),
      ),
    ));

    void tapSpanText(String target) {
      TapGestureRecognizer? recognizer;
      for (final text in tester.widgetList<RichText>(find.bySubtype<RichText>())) {
        text.text.visitChildren((span) {
          if (span is TextSpan && span.toPlainText() == target && span.recognizer is TapGestureRecognizer) {
            recognizer = span.recognizer! as TapGestureRecognizer;
            return false;
          }
          return true;
        });
        if (recognizer != null) break;
      }
      expect(recognizer, isNotNull, reason: 'missing link recognizer for $target');
      recognizer!.onTap!();
    }

    tapSpanText('calc link');
    await tester.pump();
    expect(opened, ['/repo/src/calc.js']);

    tapSpanText('lib/helper.dart');
    await tester.pump();
    expect(opened, ['/repo/src/calc.js', '/repo/lib/helper.dart']);

    tapSpanText('docs');
    await tester.pumpAndSettle();
    expect(find.textContaining('example.org', findRichText: true), findsWidgets, reason: 'external address is shown before opening');
    expect(opened.length, 2);
    expect(copied, isNull, reason: 'nothing is copied or opened until the person asks');
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const ValueKey('tool-open-file /repo/src/calc.js')));
    await tester.pump();
    expect(opened.last, '/repo/src/calc.js');

    await tester.tap(find.byKey(const ValueKey('diff-file-link src/calc.js')));
    await tester.pump();
    expect(opened.length, 4);
  });

  testWidgets('file links handle file:///, drive letters, backslashes, relative paths, line numbers, and refuse unsafe targets', (tester) async {
    final opened = <String>[];
    final entries = [
      ChatEntry(
        MessageRole.agent,
        'Links: '
        '[file url](file:///repo/src/one.dart#L10), '
        '[win file url](file:///C:/repo/src/two.dart:25), '
        '[drive](C:\\repo\\src\\three.dart:30), '
        '[backslash](src\\four.dart#L40), '
        '[relative](src/five.dart:50), '
        '[range](src/six.dart#L10-L20), '
        '[unc](\\\\server\\share\\secret.txt), '
        '[remote file](file://evil.example/share/secret.txt), '
        '[script](javascript:alert(1)).',
        at: DateTime(2026, 11, 22, 10, 0),
      ),
    ];

    await tester.pumpWidget(MaterialApp(
      home: Scaffold(
        body: ChatTranscript(
          entries: entries,
          renderers: filePathRenderers(onOpenFile: opened.add, root: 'C:\\repo'),
        ),
      ),
    ));

    Future<void> tapLink(String label) async {
      TapGestureRecognizer? recognizer;
      for (final text in tester.widgetList<RichText>(find.bySubtype<RichText>())) {
        text.text.visitChildren((span) {
          if (span is TextSpan && span.toPlainText() == label && span.recognizer is TapGestureRecognizer) {
            recognizer = span.recognizer! as TapGestureRecognizer;
            return false;
          }
          return true;
        });
        if (recognizer != null) break;
      }
      expect(recognizer, isNotNull, reason: 'missing link recognizer for $label');
      recognizer!.onTap!();
      await tester.pumpAndSettle();
    }

    await tapLink('file url');
    await tapLink('win file url');
    await tapLink('drive');
    await tapLink('backslash');
    await tapLink('relative');
    await tapLink('range');
    expect(opened, [
      '/repo/src/one.dart',
      'C:/repo/src/two.dart',
      'C:\\repo\\src\\three.dart',
      'C:\\repo\\src\\four.dart',
      'C:\\repo\\src\\five.dart',
      'C:\\repo\\src\\six.dart',
    ]);

    for (final bad in ['unc', 'remote file', 'script']) {
      await tapLink(bad);
      expect(opened, hasLength(6), reason: '$bad must never open as a file');
      if (find.text('Cancel').evaluate().isNotEmpty) {
        await tester.tap(find.text('Cancel'));
        await tester.pumpAndSettle();
      } else if (find.text('Close').evaluate().isNotEmpty) {
        await tester.tap(find.text('Close'));
        await tester.pumpAndSettle();
      }
    }
  });

  testWidgets('a reply is drawn with the same words and code highlighter at every build, so a growing one is read from its last block on', (tester) async {
    final entries = [ChatEntry(MessageRole.agent, 'See `lib/helper.dart`.', at: DateTime(2026, 11, 22, 10, 0))];
    Future<({List<Object> words, Object? code, Object? followsAlso})> drawn() async {
      await tester.pumpWidget(MaterialApp(
        home: Scaffold(body: ChatTranscript(entries: entries, renderers: filePathRenderers(onOpenFile: (_) {}, root: '/repo'))),
      ));
      final widget = tester.widget<AgentMarkdown>(find.byType(AgentMarkdown));
      return (words: [...widget.words], code: widget.code, followsAlso: widget.followsAlso);
    }

    final first = await drawn();
    expect(first.words, hasLength(1));
    final second = await drawn();
    expect(second.words, first.words);
    expect(identical(second.code, first.code), isTrue);
    expect(identical(second.followsAlso, first.followsAlso), isTrue);
  });
}
