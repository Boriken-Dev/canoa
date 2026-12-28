import 'package:canoa/brand.dart';
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/l10n/app_text.dart';
import 'package:canoa/l10n/base_text.dart';
import 'package:caney/appearance.dart' show AppWords, CaneyWords, GlyphSymbol, IconSymbol, LanguageNames, WordPack;
import 'package:caney/shell.dart' show AppSection, NoticeKind, SectionRail;
import 'package:canoa/theme/look.dart';
import 'package:canoa/theme/vendor_looks.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

/// What a host lists for a look that brings its own words: two strings of the base replaced, one language of its own, one symbol
/// drawn as a glyph and another as a base symbol.
Map<String, Object?> _document() => {
  'id': 'stage',
  'label': 'Stage',
  'vendor': 'stage',
  'dark': {'accent': '#33AA55'},
  'light': {'accent': '#116633'},
  'text': {
    'default_language': 'en',
    'strings': {
      'en': {'nav.conversations': 'Scenes', 'nav.settings': 'Backstage', 'language.name': 'English'},
      'fr': {'nav.conversations': 'Scènes', 'language.name': 'Français'},
    },
    'symbols': {
      'conversations': {'glyph': '>'},
      'store': {'like': 'terminal'},
    },
  },
};

void main() {
  tearDown(vendorLooks.clear);

  group('the lookup', () {
    final pack = WordPack.parse(_document()['text'])!;

    test('without a theme every key is the base English', () {
      final text = AppText();
      expect(text('nav.conversations'), 'Conversations');
      expect(text('nav.settings_tooltip'), '${Brand.name} settings');
      expect(text('tray.open_waiting', {'count': 3}), 'Open ${Brand.name} (3 waiting for you)');
    });

    test('a theme replaces some keys and the rest fall back to the base', () {
      final text = AppText(look: pack);
      expect(text('nav.conversations'), 'Scenes');
      expect(text('nav.settings'), 'Backstage');
      expect(text('nav.store'), 'Store');
    });

    test('a language the base has replaces a word, and the theme still wins where it has one', () {
      final text = AppText(language: 'es', look: pack);
      // The theme has no Spanish: its own default language (English) comes before the base's Spanish.
      expect(text('nav.conversations'), 'Scenes');
      // A key only the base has in Spanish reads in Spanish.
      expect(text('nav.store'), 'Tienda');
      // A language the base has no text in falls back to English.
      expect(AppText(language: 'fr')('nav.store'), 'Store');
    });

    test('a language only the theme adds is offered and read', () {
      final text = AppText(language: 'fr', look: pack);
      expect(text('nav.conversations'), 'Scènes');
      expect(text('nav.store'), 'Store');
      expect(text.languages, containsAll(['en', 'es', 'fr']));
      expect(text.ownNameOfLanguage('fr'), 'Français');
      expect(AppText.resolveLanguage('fr', pack), 'fr');
      expect(AppText.resolveLanguage('fr', null), isNot('fr'));
    });

    test('a key nobody has reads as itself, and maybe says so', () {
      final text = AppText();
      expect(text('no.such.key'), 'no.such.key');
      expect(text.maybe('no.such.key'), isNull);
      expect(text.maybe('settings.section.general'), 'General');
    });

    test('a symbol is the theme\'s glyph, another base symbol, or the base one', () {
      final text = AppText(look: pack);
      expect(text.symbol('conversations'), isA<GlyphSymbol>().having((symbol) => symbol.text, 'text', '>'));
      expect(text.symbol('store'), isA<IconSymbol>().having((symbol) => symbol.icon, 'icon', baseSymbols['terminal']));
      expect(text.symbol('settings'), isA<IconSymbol>().having((symbol) => symbol.icon, 'icon', baseSymbols['settings']));
    });

    test('every word of the knowledge search page and the model pickers is in English and in Spanish', () {
      final english = baseStrings['en']!.keys.where((key) => key.startsWith('kb.') || key == 'model.unreported');
      expect(english, isNotEmpty);
      for (final key in english) {
        expect(baseStrings['es']!.containsKey(key), isTrue, reason: '$key has no Spanish');
      }
    });

    test('every word of the vault lock state is in English and in Spanish', () {
      final english = baseStrings['en']!.keys.where((key) => key.startsWith('secrets.lock.'));
      expect(english, isNotEmpty);
      for (final key in english) {
        expect(baseStrings['es']!.containsKey(key), isTrue, reason: '$key has no Spanish');
        expect(baseStrings['es']![key], isNot(baseStrings['en']![key]), reason: '$key is not translated');
      }
    });

    test('every key the base has in another language is a key of the English', () {
      final english = baseStrings[baseLanguage]!.keys.toSet();
      for (final MapEntry(key: language, value: table) in baseStrings.entries) {
        expect(english.containsAll(table.keys), isTrue, reason: '$language has keys English lacks: ${table.keys.toSet().difference(english)}');
      }
    });
  });

  group('caney\'s words', () {
    test('every key of the shell that Canoa words itself is one caney reads', () {
      final ours = canoaWords.strings['en']!.keys.where((key) => key.startsWith('shell.') && key != 'shell.sign_out');
      expect(ours, isNotEmpty);
      final theirs = AppWords('en');
      for (final key in ours) {
        expect(theirs.maybe(key), isNotNull, reason: 'caney has no $key, so nothing reads it');
      }
    });

    test('the shell reads Canoa\'s words where it has them and caney\'s elsewhere', () {
      final es = AppText(language: 'es').shell;
      expect(es.noticeKind(NoticeKind.success), 'Hecho');
      expect(es.tabMoved('Uno', 2, 3), 'Uno, movida al lugar 2 de 3');
      expect(es.more, 'Más');
      expect(es.badge(1), '1 nuevo');
      expect(es.badge(2), '2 nuevos');
      expect(es.treeRow('src', level: 1, place: 2, count: 3, open: true), 'src, nivel 1, 2 de 3, abierto');
      expect(es.resizePanel('Panel derecho'), 'Cambiar el tamaño de Panel derecho');
      expect(AppText().shell.resizeSide, 'Resize the section index');
      expect(AppText().shell.paletteResults(1), '1 result');
    });

    test('the brand\'s names are filled in: the product, its command and its configuration file', () {
      for (final language in canoaWords.languages) {
        final text = AppText(language: language);
        for (final key in canoaWords.strings[language]!.keys) {
          expect(text(key), isNot(matches(RegExp(r'\{(brand|short|cli|config_file)\}'))), reason: '$language $key');
        }
      }
      expect(AppText()('nav.settings_tooltip'), '${Brand.name} settings');
    });

    testWidgets('Flutter\'s own words are in the person\'s language, and in English where Flutter has none', (tester) async {
      late BuildContext under;
      Widget app(String? language) => MaterialApp(
        builder: (context, child) => AppTextHost(language: language, child: child!),
        home: Builder(builder: (context) {
          under = context;
          return const SizedBox();
        }),
      );
      await tester.pumpWidget(app('es'));
      await tester.pumpAndSettle();
      expect(MaterialLocalizations.of(under).cancelButtonLabel, 'Cancelar');
      await tester.pumpWidget(app('en'));
      await tester.pumpAndSettle();
      expect(MaterialLocalizations.of(under).cancelButtonLabel, 'Cancel');
    });
  });

  group('a look from the host', () {
    test('carries its text, which the look hands the widgets', () {
      vendorLooks.adopt({'looks': [_document()]});
      final look = lookFor(LookId.named('stage')!, Brightness.dark);
      expect(look.canoa.words, isNotNull);
      expect(look.canoa.words!.symbols.keys, containsAll(['conversations', 'store']));
      expect(lookFor(LookId.canoa, Brightness.dark).canoa.words, isNull);
    });

    testWidgets('the selector draws the look\'s symbol and its names, in the language the config chose', (tester) async {
      vendorLooks.adopt({'looks': [_document()]});
      final id = LookId.named('stage')!;
      Widget app(String? language, LookId look) => MaterialApp(
        theme: themeFor(look, Brightness.dark),
        builder: (context, child) => AppTextHost(language: language, child: child!),
        home: Scaffold(
          body: Builder(builder: (context) => SectionRail(
            selected: 'a',
            onSelect: (_) {},
            sections: [
              AppSection(id: 'a', label: context.t('nav.conversations'), symbol: const SymbolIcon('conversations'), main: (_) => const SizedBox()),
              AppSection(id: 'b', label: context.t('nav.store'), symbol: const SymbolIcon('store'), main: (_) => const SizedBox()),
            ],
          )),
        ),
      );

      await tester.pumpWidget(app(null, id));
      await tester.pumpAndSettle();
      expect(find.text('>'), findsOneWidget);
      expect(find.bySemanticsLabel('Scenes'), findsOneWidget);
      expect(find.bySemanticsLabel('Store'), findsOneWidget);
      expect(find.byIcon(baseSymbols['terminal']!), findsOneWidget);

      await tester.pumpWidget(app('fr', id));
      await tester.pumpAndSettle();
      expect(find.bySemanticsLabel('Scènes'), findsOneWidget);

      // The same sections under a look that sets no words draw the base: an icon, and the English names.
      await tester.pumpWidget(app('es', LookId.canoa));
      await tester.pumpAndSettle();
      expect(find.text('>'), findsNothing);
      expect(find.byIcon(baseSymbols['conversations']!), findsOneWidget);
      expect(find.bySemanticsLabel('Conversaciones'), findsOneWidget);
      expect(find.bySemanticsLabel('Tienda'), findsOneWidget);
    });
  });

  group('the language setting', () {
    test('is written only when chosen, and read back', () {
      const chosen = CanoaConfig(language: 'es');
      expect(chosen.encode(), contains('language = "es"'));
      expect(const CanoaConfig().encode(), isNot(contains('language')));
      expect(CanoaConfig.parse(chosen.encode()).language, 'es');
      expect(CanoaConfig.parse(const CanoaConfig().encode()).language, '');
    });
  });
}
