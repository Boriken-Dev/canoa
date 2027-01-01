import 'dart:convert';
import 'dart:io';
import 'package:canoa_terminal/chat.dart';
import 'package:canoa_terminal/keys.dart';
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
      defaultKeys.specs.map((spec) => spec.id).toSet(),
      hasLength(defaultKeys.specs.length),
    );
    for (final spec in defaultKeys.specs) {
      expect(spec.what, isNotEmpty);
      expect(defaultKeys.keys(spec.id), isNotEmpty);
    }
  });
  test('key collisions and unreachable chords keep defaults', () {
    final keys = TerminalKeys.fromSections({
      'shortcuts': {
        'palette': 'Mod+K',
        'show_changes': 'Cmd+D',
        'stop_turn_esc': 'F9',
        'unknown': 'F7',
      },
      'terminal_shortcuts': {
        'editor': 'F9',
        'exit': 'alt + e',
        'unqueue': 'Ctrl+A',
        'erase': 1,
        'steer': 'none',
        'paste_file': 'F6',
      },
    });
    expect(
      keys.rejected,
      unorderedEquals([
        'show_changes',
        'stop_turn_esc',
        'unknown',
        'editor',
        'exit',
        'unqueue',
        'erase',
      ]),
    );
    for (final id in keys.rejected) {
      expect(keys.keys(id), defaultKeys.keys(id));
    }
    expect(keys.keys('steer'), isEmpty);
    expect(keys.keys('paste_file'), 'F6');
  });
  test('Markdown styles headings, lists, code and emphasis', () {
    final rows = markdown(
      '# Title\n- **one** and *two*\n\x60code\x60\n\x60\x60\x60\n*literal*\n\x60\x60\x60',
    ).toList();
    expect(rows.first.last.style, Style.bold);
    expect(rows[1].first.text, '• ');
    expect(
      rows[1].map((span) => span.style),
      containsAll([Style.bold, Style.dim]),
    );
    expect(
      rows[2].where((span) => span.style == Style.bold).single.text,
      'code',
    );
    expect(rows.last.single.text, '*literal*');
    expect(rows.last.single.style, Style.bold);
  });

  test('terminal styles use default colours and can all be disabled', () async {
    for (final (plain, noColor) in [
      (false, false),
      (false, true),
      (true, false),
    ]) {
      final output = StringBuffer();
      final program = TerminalProgram.drive(
        TerminalDrive(
          bytes: const Stream.empty(),
          write: output.write,
          raw: () => () {},
          measure: () => (columns: 80, rows: 24),
          noColor: noColor,
        ),
        plain: plain,
        draw: (screen) =>
            screen.draw(markdown('`code` and *emphasis*'), const []),
        press: (_) {},
      );
      expect(await program.run(), 0);
      final text = output.toString();
      final styles = RegExp(
        r'\x1b\[([0-9;]+)m',
      ).allMatches(text).map((m) => m[1]).toSet();
      expect(
        styles,
        plain
            ? isEmpty
            : noColor
            ? {'0'}
            : {'0', '1', '2'},
      );
      expect(text, contains('code'));
      if (plain) expect(text, isNot(contains('\x1b')));
    }
  });
}
