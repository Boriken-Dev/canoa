// How a reply sits in a phone's width: a table wider than it is scrolled sideways with nothing cut off, a paragraph runs the way of its
// own first letter, and code runs left to right in a right-to-left window.
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

const _wide = '| one | two | three | four | five | six |\n|---|---|---|---|---|---|\n'
    '| a long cell of words | another long cell of words | a third long cell | a fourth long cell | a fifth long cell | the last |';

Future<void> _show(WidgetTester tester, String reply, {TextDirection direction = TextDirection.ltr}) async {
  await tester.binding.setSurfaceSize(const Size(360, 700));
  addTearDown(() => tester.binding.setSurfaceSize(null));
  await tester.pumpWidget(MaterialApp(
    home: Directionality(
      textDirection: direction,
      child: Scaffold(body: ListView(children: [AgentMarkdown(text: reply)])),
    ),
  ));
  await tester.pumpAndSettle();
}

/// The paragraph that draws [words].
RenderParagraph _paragraph(WidgetTester tester, String words) => tester.allRenderObjects
    .whereType<RenderParagraph>()
    .firstWhere((paragraph) => paragraph.text.toPlainText().contains(words));

void main() {
  testWidgets('a table wider than a phone is scrolled sideways, and its last column is reached', (tester) async {
    await _show(tester, _wide);

    expect(tester.takeException(), isNull);
    final last = find.textContaining('the last', findRichText: true);
    final before = tester.getTopLeft(last).dx;
    expect(before, greaterThan(360), reason: 'the columns keep their width');
    // The table's own middle is off the screen: the drag starts on the part that shows.
    await tester.dragFrom(Offset(180, tester.getCenter(find.byType(Table)).dy), const Offset(-2000, 0));
    await tester.pumpAndSettle();
    expect(tester.getTopRight(last).dx, lessThanOrEqualTo(360));
  });

  testWidgets('a paragraph runs the way of its first letter, and code left to right', (tester) async {
    const reply = 'Plain words.\n\nשלום עולם.\n\n```\nlet a = 1;\n```';
    await _show(tester, reply);
    expect(_paragraph(tester, 'Plain words.').textDirection, TextDirection.ltr);
    expect(_paragraph(tester, 'שלום').textDirection, TextDirection.rtl);

    await _show(tester, reply, direction: TextDirection.rtl);
    expect(_paragraph(tester, 'Plain words.').textDirection, TextDirection.ltr);
    expect(_paragraph(tester, 'let a = 1;').textDirection, TextDirection.ltr);
  });
}
