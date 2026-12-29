import 'package:caney_core/caney_core.dart';
import 'package:test/test.dart';

const _look = WordPack(
  defaultLanguage: 'en',
  strings: {
    'en': {'a': 'look en a', 'b': 'look en b'},
    'es': {'a': 'look es a'},
  },
);
const _app = WordPack(
  defaultLanguage: 'fr',
  strings: {
    'fr': {'a': 'app fr', 'b': 'app fr', 'c': 'app fr c', 'd': 'app fr d'},
    'es': {'a': 'app es', 'b': 'app es', 'c': 'app es c'},
  },
);
const _base = WordPack(
  strings: {
    'en': {'a': 'base en', 'd': 'base en', 'e': 'base en e', 'f': 'base en f'},
    'es': {'e': 'base es e'},
  },
);

void main() {
  group('the lookup', () {
    test('goes through the look, the app, caney and the key', () {
      final words = AppWords('es', look: _look, app: _app, base: _base);
      expect(words('a'), 'look es a', reason: "the look in the person's");
      expect(words('b'), 'look en b', reason: "the look's default language");
      expect(words('c'), 'app es c', reason: "the app in the person's");
      expect(words('d'), 'app fr d', reason: "the app's base language");
      expect(words('e'), 'base es e', reason: "caney's in the person's");
      expect(words('f'), 'base en f', reason: "caney's in English");
      expect(words('g'), 'g');
      expect(words.maybe('g'), isNull);
    });

    test('reads a language with some keys in the base one key by key', () {
      const app = WordPack(
        strings: {
          'en': {'one': 'One', 'two': 'Two'},
          'es': {'one': 'Uno'},
        },
      );
      final words = AppWords('es', app: app);
      expect([words('one'), words('two')], ['Uno', 'Two']);
    });

    test('lets a look replace any subset over that', () {
      const look = WordPack(
        strings: {
          'es': {'two': 'Par'},
        },
      );
      const app = WordPack(
        strings: {
          'en': {'one': 'One', 'two': 'Two', 'three': 'Three'},
          'es': {'one': 'Uno'},
        },
      );
      final words = AppWords('es', look: look, app: app);
      expect(
        [words('one'), words('two'), words('three')],
        ['Uno', 'Par', 'Three'],
      );
    });

    test('falls back from a region to its language', () {
      const app = WordPack(
        strings: {
          'en': {'bus': 'bus', 'car': 'car', 'hi': 'hi'},
          'es': {'bus': 'autobús', 'car': 'coche'},
          'es-PR': {'bus': 'guagua'},
        },
      );
      for (final tag in ['es-PR', 'es_PR', 'es_pr']) {
        final words = AppWords(tag, app: app);
        expect(words.language, 'es-PR');
        expect(
          [words('bus'), words('car'), words('hi')],
          ['guagua', 'coche', 'hi'],
        );
      }
      expect(AppWords('es-MX', app: app)('bus'), 'autobús');
    });
  });

  group('filling in', () {
    const app = WordPack(
      strings: {
        'en': {'hi': '{brand} ({short}) greets {who} {who}, {gone}'},
      },
    );

    test('puts the brand and the arguments in, in one pass', () {
      final words = AppWords(
        'en',
        app: app,
        brand: const AppBrand(name: 'Acme {who}', shortName: 'A'),
      );
      expect(
        words('hi', {'who': '{brand}'}),
        'Acme {who} (A) greets {brand} {brand}, {gone}',
      );
    });

    test('leaves what it has nothing for, and takes an argument first', () {
      expect(AppWords('en', app: app)('hi'), app.strings['en']!['hi']);
      final words = AppWords(
        'en',
        app: app,
        brand: const AppBrand(name: 'Acme'),
      );
      expect(
        words('hi', {'brand': 'Other', 'who': 1}),
        startsWith('Other (Acme) greets 1 1'),
      );
    });

    test("fills the brand's own names, in the same one pass", () {
      const own = WordPack(
        strings: {
          'en': {
            'run': '{cli} reads {config_file} of {brand}, not {other}',
            'files.other': '{count} files for {cli}',
          },
        },
      );
      final words = AppWords(
        'en',
        app: own,
        brand: const AppBrand(
          name: 'Acme',
          names: {'cli': 'acme', 'config_file': 'acme.cfg {cli}'},
        ),
      );
      expect(words('run'), 'acme reads acme.cfg {cli} of Acme, not {other}');
      expect(words('run', {'cli': 'other-cli'}), startsWith('other-cli reads'));
      expect(words.count('files', 2), '2 files for acme');
    });

    test('refuses a name that would replace the brand or the short one', () {
      for (final taken in ['brand', 'short']) {
        final brand = AppBrand(name: 'Acme', names: {taken: 'x'});
        expect(() => brand.names, throwsArgumentError, reason: taken);
        expect(() => AppWords('en', brand: brand), throwsArgumentError);
      }
      expect(const AppBrand(name: 'Acme').names, isEmpty);
    });
  });

  group('count', () {
    const app = WordPack(
      strings: {
        'en': {
          'files.none': 'No files',
          'files.one': '{count} file',
          'files.other': '{count} files',
          'cats.one': '{count} cat',
          'cats.other': '{count} cats',
        },
        'fr': {
          'files.one': '{count} fichier',
          'files.other': '{count} fichiers',
        },
        'ru': {
          'files.one': '{count} файл',
          'files.few': '{count} файла',
          'files.many': '{count} файлов',
          'files.other': '{count} файла',
        },
        'es': {
          'files.one': '{count} archivo',
          'files.other': '{count} archivos',
        },
      },
    );
    String files(String language, num n) =>
        AppWords(language, app: app).count('files', n);

    test("picks the form by the language's plural rules", () {
      expect([files('en', 1), files('en', 2)], ['1 file', '2 files']);
      expect(
        [files('fr', 0), files('fr', 1), files('fr', 2)],
        ['0 fichier', '1 fichier', '2 fichiers'],
      );
      expect(
        [files('ru', 21), files('ru', 3), files('ru', 5)],
        ['21 файл', '3 файла', '5 файлов'],
      );
      expect(files('es-PR', 1), '1 archivo');
    });

    test('takes .none for none where there is one', () {
      expect(files('en', 0), 'No files');
      expect(AppWords('en', app: app).count('cats', 0), '0 cats');
    });

    test("leaves .zero to the language's own form of that name", () {
      // Latvian's zero form is that of 10 and 11 too.
      const app = WordPack(
        strings: {
          'lv': {
            'things.none': 'nekā',
            'things.zero': '{count} lietu',
            'things.other': '{count} lietas',
          },
        },
      );
      final words = AppWords('lv', app: app);
      expect(
        [words.count('things', 0), words.count('things', 10)],
        ['nekā', '10 lietu'],
      );
    });

    test('leaves an argument that is null as one that is missing', () {
      const app = WordPack(
        strings: {
          'en': {'hi': '{who} of {brand}'},
        },
      );
      final words = AppWords(
        'en',
        app: app,
        brand: const AppBrand(name: 'A'),
      );
      expect(words('hi', {'who': null, 'brand': null}), '{who} of A');
    });

    test('uses the rules of the language the text is written in', () {
      // French has no "cats": the English forms, by the English rules.
      expect(AppWords('fr', app: app).count('cats', 0), '0 cats');
    });

    test('takes a form a look replaces and leaves the others', () {
      const look = WordPack(
        strings: {
          'en': {'files.one': 'a lone file'},
        },
      );
      final words = AppWords('en', look: look, app: app);
      expect(
        [words.count('files', 1), words.count('files', 5)],
        ['a lone file', '5 files'],
      );
    });

    test('takes arguments, and is the key where there is no text', () {
      expect(
        AppWords('en', app: app).count('files', 3, {'count': 'three'}),
        'three files',
      );
      expect(AppWords('en').count('dogs', 3), 'dogs');
    });
  });

  group('the fallbacks of a code', () {
    test('take the script a Chinese region implies', () {
      expect(languageFallbacks('zh-TW'), [
        'zh-TW',
        'zh-Hant-TW',
        'zh-Hant',
        'zh',
      ]);
      expect(languageFallbacks('zh-Hant-HK'), [
        'zh-Hant-HK',
        'zh-HK',
        'zh-Hant',
        'zh',
      ]);
      expect(languageFallbacks('zh_cn'), contains('zh-Hans'));
      expect(languageFallbacks('zh-MO'), contains('zh-Hant'));
      const app = WordPack(
        strings: {
          'zh': {'a': '简'},
          'zh-Hant': {'a': '繁'},
        },
      );
      expect(AppWords('zh-TW', app: app)('a'), '繁');
      expect(AppWords('zh-SG', app: app)('a'), '简');
    });

    test('know the two names of Norwegian', () {
      expect(languageFallbacks('nb-NO'), ['nb-NO', 'nb', 'no-NO', 'no']);
      expect(languageFallbacks('nn'), ['nn', 'no']);
      expect(languageFallbacks('no'), ['no', 'nb']);
    });
  });

  group('a pack', () {
    test('made in Dart is read as one from JSON', () {
      const pack = WordPack(
        defaultLanguage: 'pt_br',
        strings: {
          'pt_BR': {'a': 'A', 'b': 'B'},
          'pt-br': {'b': 'Bê', 'c': 'C'},
          '': {'a': 'nobody'},
          'xx': {},
        },
      );
      expect(pack.languages, ['pt-BR']);
      final words = AppWords('pt-BR', app: pack);
      expect([words('a'), words('b'), words('c')], ['A', 'Bê', 'C']);
      expect(AppWords('de', app: pack)('c'), 'C');
    });

    test('from JSON joins two spellings and skips an empty language', () {
      final pack = WordPack.parse({
        'strings': {
          'es-PR': {'a': 'A'},
          'es_PR': {'b': 'B'},
          '': {'a': 'nobody'},
        },
      })!;
      expect(pack.strings, {
        'es-PR': {'a': 'A', 'b': 'B'},
      });
    });

    test('is read from JSON, skipping what it does not know', () {
      final pack = WordPack.parse('''
        {"default_language": "en", "future": 1,
         "strings": {"en": {"a": "A", "n": 4}, "es_PR": {"a": "Á"}, "xx": 3, "yy": {}},
         "symbols": {"prompt": ">", "send": {"like": "prompt"}, "bad": {"x": 1}, "worse": 9}}
      ''')!;
      expect(pack.defaultLanguage, 'en');
      expect(pack.strings, {
        'en': {'a': 'A'},
        'es-PR': {'a': 'Á'},
      });
      expect(pack.symbols, {
        'prompt': const WordSymbol.glyph('>'),
        'send': const WordSymbol.like('prompt'),
      });
    });

    test('is nothing when nothing in it is known', () {
      expect(WordPack.parse(null), isNull);
      expect(WordPack.parse('not json'), isNull);
      expect(WordPack.parse('[1]'), isNull);
      expect(WordPack.parse({'strings': 3}), isNull);
    });
  });

  group('a symbol', () {
    const look = WordPack(
      symbols: {
        'send': WordSymbol.like('go'),
        'loop': WordSymbol.like('loop'),
        'lost': WordSymbol.like('nowhere'),
      },
    );
    const app = WordPack(
      symbols: {'go': WordSymbol.glyph('>'), 'send': WordSymbol.glyph('^')},
    );

    test('is nothing when no pack draws it', () {
      expect(AppWords('en').symbol('send'), isNull);
    });

    test("is the look's over the app's, and follows another's name", () {
      final words = AppWords('en', look: look, app: app);
      expect(words.symbol('send'), const WordSymbol.glyph('>'));
      expect(words.symbol('go'), const WordSymbol.glyph('>'));
      expect(words.symbol('loop'), isNull);
      expect(words.symbol('lost'), isNull);
    });
  });
}
