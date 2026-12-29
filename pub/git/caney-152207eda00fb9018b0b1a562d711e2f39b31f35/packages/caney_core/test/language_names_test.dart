import 'dart:io';

import 'package:caney_core/caney_core.dart';
import 'package:caney_core/language_names.dart';
import 'package:test/test.dart';

const _iso6391 =
    'aa ab ae af ak am an ar as av ay az ba be bg bi bm bn bo br bs ca ce ch co cr cs cu cv cy da de dv dz ee el en eo es '
    'et eu fa ff fi fj fo fr fy ga gd gl gn gu gv ha he hi ho hr ht hu hy hz ia id ie ig ii ik io is it iu ja jv ka kg ki '
    'kj kk kl km kn ko kr ks ku kv kw ky la lb lg li ln lo lt lu lv mg mh mi mk ml mn mr ms mt my na nb nd ne ng nl nn no '
    'nr nv ny oc oj om or os pa pi pl ps pt qu rm rn ro ru rw sa sc sd se sg si sk sl sm sn so sq sr ss st su sv sw ta te '
    'tg th ti tk tl tn to tr ts tt tw ty ug uk ur uz ve vi vo wa wo xh yi yo za zh zu';

void main() {
  test('names a language in the one read, and in its own', () {
    expect(languageName('ja', inLanguage: 'en'), 'Japanese');
    expect(languageName('ja', inLanguage: 'es'), 'japonés');
    expect(languageName('ja', inLanguage: 'es-PR'), 'japonés');
    expect(languageName('ja'), '日本語');
    expect(languageName('es'), 'Español');
    expect(languageName('en'), 'English');
  });

  test('reads both forms of ISO 639-2 and the usual of 639-3', () {
    for (final (code, name) in [
      ('jpn', 'Japanese'),
      ('fre', 'French'),
      ('fra', 'French'),
      ('ger', 'German'),
      ('chi', 'Chinese'),
      ('zho', 'Chinese'),
      ('spa', 'Spanish'),
      ('dut', 'Dutch'),
      ('gre', 'Greek'),
      ('per', 'Persian'),
      ('cmn', 'Chinese'),
      ('yue', 'Cantonese'),
      ('fil', 'Filipino'),
    ]) {
      expect(languageName(code, inLanguage: 'en'), name, reason: code);
    }
  });

  test('reads a region or a script, however it is written', () {
    expect(languageName('pt-BR', inLanguage: 'en'), 'Brazilian Portuguese');
    expect(languageName('pt_br', inLanguage: 'en'), 'Brazilian Portuguese');
    expect(languageName('zh-Hant', inLanguage: 'en'), 'Traditional Chinese');
    expect(languageName('zh-TW', inLanguage: 'en'), 'Traditional Chinese');
    expect(languageName('zh-Hant-HK', inLanguage: 'en'), 'Traditional Chinese');
    expect(languageName('es-PR', inLanguage: 'en'), 'Spanish (PR)');
  });

  test('is the code itself when it is unknown', () {
    for (final code in ['qqq', 'xx-YY', '', 'Commentary']) {
      expect(languageName(code, inLanguage: 'en'), code);
      expect(languageName(code), code);
    }
  });

  test('has every code of ISO 639-1, in English, Spanish and its own', () {
    for (final code in _iso6391.split(' ')) {
      for (final reader in ['en', 'es', null]) {
        final name = languageName(code, inLanguage: reader);
        expect(name, isNot(code), reason: '$code $reader');
        expect(name, isNotEmpty, reason: '$code $reader');
      }
    }
  });

  test("finds a pack's name by whatever code a track carries", () {
    const app = WordPack(
      strings: {
        'fr': {'language.ja': 'japonais', 'language.zh-Hant': 'chinois'},
        'ja': {'language.name': 'にほんご'},
      },
    );
    final words = AppWords('fr', app: app);
    for (final code in ['ja', 'jpn', 'JPN']) {
      expect(words.nameOfLanguage(code), 'japonais', reason: code);
    }
    // What the key that answers does not say follows it.
    expect(words.nameOfLanguage('ja-JP'), 'japonais (JP)');
    expect(words.nameOfLanguage('zh-TW'), 'chinois (TW)');
    expect(words.nameOfLanguage('zh-Hant'), 'chinois');
    expect(words.ownNameOfLanguage('jpn'), 'にほんご');
  });

  test(
    "keeps the table's name for a region or a script over a shorter key",
    () {
      const app = WordPack(
        strings: {
          'en': {
            'language.pt': 'Portuguese (ours)',
            'language.es': 'Spanish (ours)',
            'language.zh': 'Chinese (ours)',
          },
        },
      );
      final words = AppWords('en', app: app);
      for (final code in [
        'pt-BR',
        'pt_PT',
        'es-419',
        'zh-Hant',
        'zh-Hans',
        'zh-TW',
        'zh-Hant-HK',
      ]) {
        expect(
          words.nameOfLanguage(code),
          languageName(code, inLanguage: 'en'),
          reason: code,
        );
      }
      expect(words.nameOfLanguage('por'), 'Portuguese (ours)');
      expect(words.nameOfLanguage('es-PR'), 'Spanish (ours) (PR)');
      // A key of the whole code is the pack's own word for it.
      const exact = WordPack(
        strings: {
          'en': {'language.pt-BR': 'Brazilian (ours)'},
        },
      );
      expect(
        AppWords('en', app: exact).nameOfLanguage('pt_br'),
        'Brazilian (ours)',
      );
    },
  );

  test('carries the notice the names ask for', () {
    final licence = File('LICENSE').readAsStringSync();
    expect(licence, contains('Mozilla Public License Version 2.0'));
    expect(licence, contains('UNICODE LICENSE V3'));
    expect(licence, contains('Copyright © 1991-'));
  });

  test("takes a pack's names first", () {
    const app = WordPack(
      strings: {
        'fr': {'language.name': 'Français', 'language.ja': 'japonais'},
      },
    );
    final words = AppWords('fr', app: app);
    expect(words.nameOfLanguage('ja'), 'japonais');
    expect(words.ownNameOfLanguage('fr'), 'Français');
    expect(words.ownNameOfLanguage('ja'), '日本語');
    expect(words.nameOfLanguage('de'), 'German');
  });
}
