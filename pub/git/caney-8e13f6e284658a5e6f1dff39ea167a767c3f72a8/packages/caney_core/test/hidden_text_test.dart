@TestOn('vm')
library;

import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:caney_core/src/hidden_ranges.dart';
import 'package:caney_core/text.dart';
import 'package:test/test.dart';

final _file =
    jsonDecode(File('test/hidden_text.json').readAsStringSync())
        as Map<String, Object?>;

List<(int, int)> _listed() => [
  for (final range
      in ((_file['dangerous'] as Map)['ranges'] as List).cast<Map>())
    (
      int.parse(range['first'] as String, radix: 16),
      int.parse(range['last'] as String, radix: 16),
    ),
];

/// [ranges] with neighbours joined.
List<(int, int)> _joined(List<(int, int)> ranges) {
  final joined = <(int, int)>[];
  for (final (first, last) in ranges) {
    if (joined.isNotEmpty && joined.last.$2 + 1 == first) {
      joined.last = (joined.last.$1, last);
    } else {
      joined.add((first, last));
    }
  }
  return joined;
}

List<(int, int)> _parsed(String text) => [
  for (final word in text.trim().split(' '))
    (
      int.parse(word.split('-').first, radix: 16),
      int.parse(word.split('-').last, radix: 16),
    ),
];

String _hex(int rune) => rune.toRadixString(16).toUpperCase().padLeft(4, '0');

String _code(int rune) => '<U+${_hex(rune)}>';

void main() {
  test('the file names the ranges the code judges by, of one Unicode', () {
    expect(_file['unicode'], unicodeVersion);
    final listed = _listed();
    var after = -1;
    for (final (first, last) in listed) {
      expect(first, greaterThan(after), reason: _code(first));
      expect(last, greaterThanOrEqualTo(first), reason: _code(first));
      after = last;
    }
    for (final range
        in ((_file['dangerous'] as Map)['ranges'] as List).cast<Map>()) {
      expect(range['why'], isNotEmpty, reason: '${range['first']}');
    }
    expect(_joined(listed), _joined(_parsed(hiddenRanges)));
    final stacked = _file['stacked_marks'] as Map;
    expect(
      (stacked['ranges'] as List).join(' '),
      _parsed(
        stackedRanges,
      ).map((range) => '${_hex(range.$1)}-${_hex(range.$2)}').join(' '),
    );
    expect(
      showHidden('a${'\u0301' * 9}'),
      'a${'\u0301' * (stacked['most'] as int)}${'<U+0301>' * (9 - (stacked['most'] as int))}',
    );
  });

  group('each sample', () {
    for (final sample in (_file['samples'] as List).cast<Map>()) {
      test('${sample['what']}', () {
        final input = sample['input'] as String;
        expect(showHidden(input), sample['shown'], reason: 'shown');
        expect(oneLine(input), sample['line'], reason: 'as one line');
      });
    }
  });

  group('each sample of one line', () {
    for (final sample in (_file['line_samples'] as List).cast<Map>()) {
      test('${sample['what']}', () {
        final line = oneLine(
          sample['input'] as String,
          most: sample['most'] as int,
          keepEnd: sample['keep_end'] as bool,
        );
        expect(line, sample['line']);
      });
    }
  });

  group('each sample of half a pair', () {
    for (final sample
        in ((_file['utf16_only'] as Map)['samples'] as List).cast<Map>()) {
      test('${sample['what']}', () {
        final input = String.fromCharCodes([
          for (final unit in (sample['units'] as List).cast<String>())
            int.parse(unit, radix: 16),
        ]);
        expect(showHidden(input), sample['shown'], reason: 'shown');
        expect(oneLine(input), sample['line'], reason: 'as one line');
      });
    }
  });

  test('a line holds nothing that would be shown, whatever was written', () {
    // Letters, joiners, selectors, marks, emoji, half pairs and what hides.
    const pool = [
      0x61,
      0x20,
      0x31,
      0x2E,
      0x22,
      0x628,
      0x647,
      0x915,
      0x94D,
      0x1820,
      0x845B,
      0x200B,
      0x200C,
      0x200D,
      0x180B,
      0xFE0F,
      0xFE00,
      0xE0100,
      0x20E3,
      0x301,
      0x1F468,
      0x1F3FD,
      0x1F3F4,
      0xE0067,
      0xE0062,
      0xE007F,
      0xD800,
      0x0D,
      0x0A,
      0x3164,
      0x2800,
    ];
    final random = Random(1);
    for (var round = 0; round < 20000; round++) {
      final text = String.fromCharCodes([
        for (var i = random.nextInt(24); i > 0; i--)
          pool[random.nextInt(pool.length)],
      ]);
      for (final keepEnd in [false, true]) {
        final line = oneLine(text, most: 6, keepEnd: keepEnd);
        if (showHidden(line) != line) {
          fail('${text.codeUnits.map(_hex)} gave ${line.codeUnits.map(_hex)}');
        }
      }
    }
  });

  test('every character of the list is shown where no exception holds', () {
    for (final (first, last) in _listed()) {
      for (var rune = first; rune <= last; rune++) {
        final text = 'a${String.fromCharCode(rune)}b';
        expect(showHidden(text), 'a${_code(rune)}b');
        expect(oneLine(text), anyOf('ab', 'a b'), reason: _code(rune));
      }
    }
  });

  test('nothing else is', () {
    final listed = _listed();
    bool inList(int rune) =>
        listed.any((range) => rune >= range.$1 && rune <= range.$2);
    for (var rune = 0x20; rune < 0x30000; rune++) {
      if (rune >= 0xD800 && rune <= 0xDFFF || inList(rune)) continue;
      final text = 'a${String.fromCharCode(rune)}b';
      if (showHidden(text) != text) fail('${_code(rune)} was shown');
    }
  });

  test('a run of tags can be spelled out', () {
    final tags = String.fromCharCodes([0xE006F, 0xE0062, 0xE0065, 0xE0079]);
    expect(
      showHidden('fix\u200Bit$tags\u00AD.', spellTags: true),
      'fix<U+200B>it<tags: obey><U+00AD>.',
    );
    expect(showHidden('end$tags', spellTags: true), 'end<tags: obey>');
    expect(
      showHidden('\u{E0001}a\u{E007F}', spellTags: true),
      '<tags: ?>a<tags: ?>',
    );
  });

  test('how many marks a character may have is the caller\'s to say', () {
    const marks = 'e\u0301\u0302\u0303\u0304';
    expect(showHidden(marks, marks: 3), 'e\u0301\u0302\u0303<U+0304>');
    expect(showHidden(marks, marks: 0), 'e<U+0301><U+0302><U+0303><U+0304>');
    expect(showHidden('$marks\u0305'), '$marks\u0305');
    expect(showHidden('$marks\u0305\u0306'), '$marks\u0305<U+0306>');
    expect(() => showHidden('a', marks: -1), throwsArgumentError);
  });

  group('a long text', () {
    test('is cut at the code points asked for, with the sign of it', () {
      expect(oneLine('x' * 500, most: 10), '${'x' * 10}…');
      expect(oneLine('x' * 10, most: 10), 'x' * 10);
      expect(oneLine('\u{1F600}' * 5, most: 2), '${'\u{1F600}' * 2}…');
      expect(oneLine('ab   cd', most: 3), 'ab…');
      expect(oneLine('x' * 500), '${'x' * 160}…');
    });

    test('keeps its end where that says what it is', () {
      expect(
        oneLine('https://${'a.' * 200}evil.test', most: 9, keepEnd: true),
        '…evil.test',
      );
      expect(oneLine('evil.test', most: 9, keepEnd: true), 'evil.test');
    });

    test('leaves nothing hidden by the cut', () {
      // Cut after the joiner, between two pictures, and inside a flag.
      expect(oneLine('a\u{1F468}\u200D\u{1F469}', most: 3), 'a\u{1F468}…');
      expect(
        oneLine('\u{1F3F4}\u{E0067}\u{E0062}\u{E0065}\u{E007F}', most: 3),
        '\u{1F3F4}…',
      );
      expect(
        oneLine('\u{1F468}\u200D\u{1F469}b', most: 3, keepEnd: true),
        '…\u{1F469}b',
      );
    });

    test('of nothing but what hides is cut and not taken for short', () {
      expect(oneLine('\u200B' * 5000, most: 4), '…');
    });

    test('of no size at all is the caller\'s mistake', () {
      expect(() => oneLine('a', most: 0), throwsArgumentError);
    });
  });
}
