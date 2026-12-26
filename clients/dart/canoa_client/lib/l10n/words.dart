import 'package:meta/meta.dart';

import '../brand.dart';
import 'base_text.dart';
import 'text_pack.dart';

/// Every word a program shows, resolved for one language and one theme's text.
///
/// A key is looked up in the theme's text for the person's language, in the theme's own default language, in the base text for the
/// person's language and in the base English; a key none of them has reads as itself. `{brand}`, `{short}`, `{config_file}` and
/// `{cli}` (the command line's name) in a text are the build's names; other `{name}`s come from the call's arguments.
@immutable
class Words {
  const Words({this.language = baseLanguage, this.pack});

  /// The language the person reads, as its code (`en`, `es`).
  final String language;

  /// The theme's own text, or null when the theme draws the base.
  final TextPack? pack;

  /// The text [key] names, with `{name}` in it replaced by [args]`[name]`.
  String call(String key, [Map<String, Object?> args = const {}]) => _fill(_find(key) ?? key, args);

  /// The text [key] names, or null when neither the theme nor the base has one: for a name that may come from elsewhere, such as a
  /// section a provider adds, which is called what it says when nothing here does.
  String? maybe(String key, [Map<String, Object?> args = const {}]) {
    final raw = _find(key);
    return raw == null ? null : _fill(raw, args);
  }

  String? _find(String key) {
    final theme = pack?.strings;
    final themeDefault = pack?.defaultLanguage;
    return theme?[language]?[key] ??
        (themeDefault == null ? null : theme?[themeDefault]?[key]) ??
        baseStrings[language]?[key] ??
        baseStrings[baseLanguage]![key];
  }

  static String _fill(String raw, Map<String, Object?> args) {
    var text = raw
        .replaceAll('{brand}', Brand.name)
        .replaceAll('{short}', Brand.shortName)
        .replaceAll('{config_file}', Brand.configFile)
        .replaceAll('{cli}', Brand.program);
    for (final MapEntry(key: name, value: value) in args.entries) {
      text = text.replaceAll('{$name}', '$value');
    }
    return text;
  }

  /// The languages the person can choose: the base's and the theme's, each by its code.
  List<String> get languages => {...baseStrings.keys, ...?pack?.languages}.toList()..sort();

  /// What a language calls itself, from its own bundle (its code where no bundle names it).
  String languageName(String code) => pack?.strings[code]?['language.name'] ?? baseStrings[code]?['language.name'] ?? code;

  /// The first of [candidates] that text exists for, else English.
  static String languageAmong(Iterable<String?> candidates, TextPack? pack) {
    final available = {...baseStrings.keys, ...?pack?.languages};
    for (final candidate in candidates) {
      if (candidate != null && available.contains(candidate)) return candidate;
    }
    return baseLanguage;
  }
}
