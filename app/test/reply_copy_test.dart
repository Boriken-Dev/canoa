// What a person gets when they drag over a conversation and copy: each message, paragraph, list item, table row and line of code on a
// line of its own, a table's cells by tab, and no words of a button.
import 'package:canoa/chat/file_links.dart';
import 'package:canoa/session_store.dart' show MessageRole;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

const _reply = 'First paragraph.\n\nSee `lib/helper.dart` and the second paragraph.\n\n- item one\n- item two\n\n'
    '| name | count |\n|---|---|\n| apples | 3 |\n\n```\nline one\nline two\n```';

void main() {
  testWidgets('a drag over several messages copies paragraphs, lists, tables and code on lines of their own', (tester) async {
    String? copied;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') copied = (call.arguments as Map)['text'] as String?;
      return null;
    });
    addTearDown(() => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, null));
    await tester.binding.setSurfaceSize(const Size(900, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));

    final at = DateTime(2026, 11, 22, 10, 0);
    final entries = [
      ChatEntry(MessageRole.user, 'The question', at: at),
      ChatEntry(MessageRole.agent, _reply, at: at),
      ChatEntry(MessageRole.user, 'Thanks', at: at),
    ];
    await tester.pumpWidget(MaterialApp(
      home: Scaffold(
        body: ChatTranscript(entries: entries, renderers: filePathRenderers(onOpenFile: (_) {}, root: '/repo')),
      ),
    ));
    await tester.pumpAndSettle();

    final from = tester.getTopLeft(find.text('The question')) + const Offset(1, 2);
    final to = tester.getBottomRight(find.text('Thanks')) - const Offset(1, 2);
    final drag = await tester.startGesture(from, kind: PointerDeviceKind.mouse);
    await tester.pump(const Duration(milliseconds: 100));
    await drag.moveTo(to);
    await tester.pump(const Duration(milliseconds: 100));
    await drag.up();
    await tester.pump(const Duration(milliseconds: 100));
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyC);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pump(const Duration(milliseconds: 100));

    expect(copied?.split('\n').where((line) => line.isNotEmpty).toList(), [
      'The question',
      'First paragraph.',
      'See lib/helper.dart and the second paragraph.',
      'item one',
      'item two',
      'name\tcount',
      'apples\t3',
      'line one',
      'line two',
      'Thanks',
    ]);
  });

  testWidgets("a code block's button copies its code and nothing else", (tester) async {
    String? copied;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') copied = (call.arguments as Map)['text'] as String?;
      return null;
    });
    addTearDown(() => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, null));

    await tester.pumpWidget(MaterialApp(
      home: Scaffold(
        body: ChatTranscript(
          entries: [ChatEntry(MessageRole.agent, _reply, at: DateTime(2026, 11, 22, 10, 0))],
          renderers: filePathRenderers(onOpenFile: (_) {}, root: '/repo'),
        ),
      ),
    ));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Copy the code'));
    await tester.pump(const Duration(seconds: 3));

    expect(copied?.trimRight(), 'line one\nline two');
  });
}
