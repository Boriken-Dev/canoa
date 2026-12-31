import 'dart:convert';
import 'dart:io';
import 'package:canoa_terminal/chat.dart';
import 'package:caney_tui/caney_tui.dart';
import 'package:test/test.dart';

void main() {
  for (final plain in [false, true]) {
    test('startup failure shows a plain reason, plain=$plain', () async {
      final binary = Platform.environment['CANOA_TEST_TUI'];
      final p = await Process.start(binary ?? Platform.resolvedExecutable, [
        if (binary == null) 'bin/canoa_tui.dart',
        if (plain) '--plain',
        './missing-acp-program',
      ], environment: plain ? null : {'TERM': 'dumb'});
      final output = p.stdout.transform(utf8.decoder).join();
      expect(await p.exitCode, 1);
      final data = await output;
      expect(data, isNot(contains('\x1b')));
      expect(data, contains('missing-acp-program'));
    });
  }
  test('hints use the shared chord spelling', () {
    expect(tr('ready'), contains('Alt+Enter'));
    expect(tr('ready'), contains('Ctrl+D'));
    expect(tr('working'), contains('Esc'));
    expect(tr('ready'), contains('Ctrl+C'));
    expect(
      keyTable.specs.map((spec) => spec.id).toSet(),
      hasLength(keyTable.specs.length),
    );
    for (final spec in keyTable.specs) {
      expect(spec.what, isNotEmpty);
      expect(keyTable.keys(spec.id), isNotEmpty);
    }
  });
  test('Markdown styles headings, lists, code and emphasis', () {
    final rows = markdown(
      '# Title\n- **one** and *two*\n\x60code\x60\n\x60\x60\x60\n*literal*\n\x60\x60\x60',
    ).toList();
    expect(rows.first.last.style, Style.bold);
    expect(rows[1].first.text, '• ');
    expect(
      rows[1].map((span) => span.style),
      containsAll([Style.bold, Style.italic]),
    );
    expect(
      rows[2].where((span) => span.style == Style.code).single.text,
      'code',
    );
    expect(rows.last.single.text, '*literal*');
  });
}
