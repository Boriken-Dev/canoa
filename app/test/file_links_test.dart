import 'package:canoa/chat/agent_events.dart';
import 'package:canoa/chat/file_links.dart';
import 'package:canoa/chat/web_picture.dart';
import 'package:canoa/highlight/highlighted.dart';
import 'package:canoa/l10n/app_text.dart';
import 'package:canoa/served/host_files.dart';
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart';
import 'package:flutter/gestures.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

final class _FileHost implements WorkspaceFiles {
  final calls = <(String, String?)>[];

  @override
  Future<HostFolderListing> listFolders({String? path, bool hidden = false, bool files = false}) async {
    calls.add(('list', path));
    return HostFolderListing(path: path!, parent: null, entries: const [], more: false);
  }

  @override
  Future<HostFileRead> readFile(String path, {int? maxBytes}) async {
    calls.add(('read', path));
    throw StateError('unexpected read');
  }
}

void _pressSpan(WidgetTester tester, String label) {
  for (final text in tester.widgetList<RichText>(find.bySubtype<RichText>())) {
    TapGestureRecognizer? press;
    text.text.visitChildren((span) {
      if (span is TextSpan && span.toPlainText() == label && span.recognizer is TapGestureRecognizer) {
        press = span.recognizer! as TapGestureRecognizer;
        return false;
      }
      return true;
    });
    if (press != null) {
      press!.onTap!();
      return;
    }
  }
  fail('missing link recognizer for $label');
}

void main() {
  for (final (markdown, label, address) in [
    (r'`\\server\share\a.txt`', r'\\server\share\a.txt', r'\\server\share\a.txt'),
    ('`//server/share/a.txt`', '//server/share/a.txt', '//server/share/a.txt'),
    ('`file://server/share/a.txt`', 'file://server/share/a.txt', 'file://server/share/a.txt'),
    (r'`file://server\share\a.txt`', r'file://server\share\a.txt', r'file://server\share\a.txt'),
    ('[share](//server/share/a.txt)', 'share', '//server/share/a.txt'),
    ('[share](%2F%2Fserver/share/a.txt)', 'share', '//server/share/a.txt'),
  ]) {
    testWidgets('a share needs confirmation before a host call for $markdown', (tester) async {
      final host = _FileHost();
      await tester.pumpWidget(MaterialApp(home: Scaffold(body: ChatTranscript(
        entries: [ChatEntry(MessageRole.agent, markdown, at: DateTime(2026))],
        renderers: filePathRenderers(root: r'C:\repo', onOpenFile: (path) { host.listFolders(path: path); }),
      ))));
      _pressSpan(tester, label);
      await tester.pumpAndSettle();
      expect(host.calls, isEmpty);
      final dialogAddress = find.byKey(const Key('address'));
      expect(dialogAddress, findsOneWidget);
      expect(tester.widget<Text>(dialogAddress).textSpan!.toPlainText(includeSemanticsLabels: false), address);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(host.calls, isEmpty);
      _pressSpan(tester, label);
      await tester.pumpAndSettle();
      await tester.pump(const Duration(milliseconds: 600));
      await tester.tap(find.text('Open'));
      await tester.pumpAndSettle();
      expect(host.calls.single.$1, 'list');
      expect(host.calls.single.$2!.replaceAll(r'\', '/'), '//server/share/a.txt');
    });
  }

  for (final (markdown, shown) in [
    ('[notes](\\\\server\\share\\a.txt)', r'\\server\share\a.txt'),
    ('[notes](file://server/share/a%20b.txt)', r'\\server\share\a b.txt'),
  ]) {
    testWidgets('a link to a file of another computer asks before the host is asked anything: $markdown', (tester) async {
      final host = _FileHost();
      await tester.pumpWidget(MaterialApp(home: Scaffold(body: ChatTranscript(
        entries: [ChatEntry(MessageRole.agent, markdown, at: DateTime(2026))],
        renderers: filePathRenderers(root: r'C:\repo', onOpenFile: (path) { host.listFolders(path: path); }),
      ))));
      _pressSpan(tester, 'notes');
      await tester.pumpAndSettle();
      expect(host.calls, isEmpty);
      expect(tester.widget<Text>(find.byKey(const Key('address'))).textSpan!.toPlainText(includeSemanticsLabels: false), shown);
      await tester.pump(const Duration(milliseconds: 600));
      await tester.tap(find.text('Open'));
      await tester.pumpAndSettle();
      expect(host.calls, [('list', shown)]);
    });
  }

  testWidgets("a share by Windows' own name for it needs confirmation too", (tester) async {
    const path = r'\??\UNC\server\share\a.txt';
    final opened = <String>[];
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: ChatTranscript(
      entries: [ChatEntry(MessageRole.agent, '`$path`', at: DateTime(2026))],
      renderers: filePathRenderers(root: r'C:\repo', onOpenFile: opened.add),
    ))));
    _pressSpan(tester, path);
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('address')), findsOneWidget);
    expect(opened, isEmpty);
  });

  testWidgets('relative Markdown file links are decoded exactly once', (tester) async {
    final opened = <String>[];
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: ChatTranscript(
      entries: [ChatEntry(MessageRole.agent, '[guide](docs/año%20new%2520.md) and `docs/literal%20.md`', at: DateTime(2026))],
      renderers: filePathRenderers(root: '/repo', onOpenFile: opened.add),
    ))));
    _pressSpan(tester, 'guide');
    _pressSpan(tester, 'docs/literal%20.md');
    expect(opened, ['/repo/docs/año new%20.md', '/repo/docs/literal%20.md']);
  });

  testWidgets('tool locations and diffs on a share ask before opening', (tester) async {
    const path = r'\\server\share\a.txt';
    final host = _FileHost();
    final tool = ToolCall('share-tool')
      ..apply({
        'title': 'Edit file',
        'kind': 'edit',
        'status': 'failed',
        'locations': [{'path': path}],
        'content': [{'type': 'diff', 'path': path, 'oldText': 'one', 'newText': 'two'}],
      }, const ChatLimits());
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: ChatTranscript(
      entries: [ChatEntry(MessageRole.tool, '', at: DateTime(2026), tool: tool)],
      renderers: filePathRenderers(root: r'C:\repo', onOpenFile: (path) { host.listFolders(path: path); }),
    ))));

    for (final key in ['tool-open-file $path', 'tool-location-link $path', 'diff-file-link $path']) {
      await tester.tap(find.byKey(ValueKey(key)));
      await tester.pumpAndSettle();
      expect(host.calls, isEmpty);
      expect(tester.widget<Text>(find.byKey(const Key('address'))).textSpan!.toPlainText(), path);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
    }
  });

  testWidgets('files inside a workspace on a share still open directly', (tester) async {
    const path = r'\\server\share\repo\a.txt';
    const uri = 'file://server/share/repo/a.txt';
    final host = _FileHost();
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: ChatTranscript(
      entries: [ChatEntry(MessageRole.agent, '`$path` `$uri` [inside](//server/share/repo/a.txt)', at: DateTime(2026))],
      renderers: filePathRenderers(root: '//server/share/repo', onOpenFile: (path) { host.listFolders(path: path); }),
    ))));
    for (final label in [path, uri, 'inside']) {
      _pressSpan(tester, label);
    }
    await tester.pumpAndSettle();
    expect(host.calls, [('list', path), ('list', path), ('list', '//server/share/repo/a.txt')]);
    expect(find.byKey(const Key('address')), findsNothing);
  });

  testWidgets('a refused reply copy offers the original text in Spanish', (tester) async {
    const reply = 'Texto para copiar';
    final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') throw PlatformException(code: 'denied');
      return null;
    });
    addTearDown(() => messenger.setMockMethodCallHandler(SystemChannels.platform, null));

    await tester.pumpWidget(MaterialApp(
      builder: (_, child) => AppTextHost(language: 'es', child: child!),
      home: Scaffold(body: ChatTranscript(
        entries: [ChatEntry(MessageRole.agent, reply, at: DateTime(2026))],
        renderers: filePathRenderers(onOpenFile: null),
      )),
    ));
    await tester.tap(find.byTooltip(AppText(language: 'es')('turn.copy')));
    await tester.pumpAndSettle();
    expect(find.text('No se copió'), findsOneWidget);
    expect(find.textContaining('No se pudo copiar. Selecciónalo'), findsOneWidget);
    expect(tester.widget<TextField>(find.byType(TextField)).controller!.text, reply);
  });

  testWidgets('a reply without the Files renderer still colours code', (tester) async {
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: ChatTranscript(
      entries: [ChatEntry(MessageRole.agent, '```dart\nfinal one = 1;\n```', at: DateTime(2026))],
      renderers: withWebPictures(ChatRenderers.none),
    ))));
    expect(tester.widget<AgentMarkdown>(find.byType(AgentMarkdown)).code, same(markdownCode));
  });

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

  testWidgets('file links handle local paths and show unsupported addresses without touching Files', (tester) async {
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
        '[encoded unc](%5C%5Cserver%5Cshare%5Csecret.txt), '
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

    for (final bad in ['unc', 'remote file', 'encoded unc', 'script']) {
      await tapLink(bad);
      expect(opened, hasLength(6), reason: '$bad must never open as a file');
      expect(find.byKey(const Key('address')), findsOneWidget);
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
