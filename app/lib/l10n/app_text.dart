import 'dart:ui' show PlatformDispatcher;

import 'package:caney/appearance.dart' show AppSymbol, AppWords, AppWordsScope, CaneyWords, IconSymbol, WordPack;
import 'package:caney/shell.dart' show ShellWordsScope;
import 'package:canoa_client/brand.dart' show canoaBrand;
import 'package:material_ui/material_ui.dart';

import '../theme/look.dart';
import 'base_text.dart';

/// Canoa's words and symbols as the app's pack of caney's [AppWords]: the client's words, and an icon for each symbol's name.
final WordPack canoaPack = WordPack(
  defaultLanguage: baseLanguage,
  strings: baseStrings,
  symbols: {for (final MapEntry(:key, :value) in baseSymbols.entries) key: IconSymbol(value)},
);

/// The words the app shows, in one language: caney's [AppWords] with Canoa's pack and brand under the look's own words.
final class AppText extends AppWords {
  AppText({String language = baseLanguage, WordPack? look}) : super(language, look: look, app: canoaPack, brand: canoaBrand);

  /// The words in English with no look's own, for a widget with no scope above it.
  static final AppText english = AppText();

  /// The words the app is showing now, for those made where no [BuildContext] is at hand (a failure a speech service reports):
  /// [AppTextHost] sets it each time the language or look changes. It is read when the words are made, never kept.
  static AppText current = english;

  /// The words of [context]'s language and look; [english] where there are none.
  static AppText of(BuildContext context) => switch (context.dependOnInheritedWidgetOfExactType<AppWordsScope>()?.words) {
    final AppText text => text,
    _ => english,
  };

  /// The languages the person can choose with [look] in force, Canoa's and the look's, each by its code.
  static List<String> offered(WordPack? look) => {...canoaPack.languages, ...?look?.languages}.toList()..sort();

  List<String> get languages => offered(look);

  /// The language to read in: [chosen] when it is offered, else the system's, else English.
  static String resolveLanguage(String? chosen, WordPack? look) {
    final available = offered(look);
    for (final candidate in [chosen, PlatformDispatcher.instance.locale.languageCode]) {
      if (candidate != null && available.contains(candidate)) return candidate;
    }
    return baseLanguage;
  }

  @override
  bool operator ==(Object other) => other is AppText && other.language == language && other.look == look;

  @override
  int get hashCode => Object.hash(language, look);
}

/// Puts the words above the app's pages, for its own widgets, caney's and Flutter's: the language chosen in the config (the system's
/// when null) and the words of the look in force, which follow the platform's language when it changes. It needs a `Localizations`
/// above it, which a `MaterialApp`'s builder has.
class AppTextHost extends StatefulWidget {
  const AppTextHost({super.key, required this.language, required this.child});

  /// `[appearance] language`: a code, or null to follow the system.
  final String? language;
  final Widget child;

  @override
  State<AppTextHost> createState() => _AppTextHostState();
}

class _AppTextHostState extends State<AppTextHost> with WidgetsBindingObserver {
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  @override
  void didChangeLocales(List<Locale>? locales) => setState(() {});

  @override
  Widget build(BuildContext context) {
    final look = Theme.of(context).extension<LookWords>()?.pack;
    final text = AppText(language: AppText.resolveLanguage(widget.language, look), look: look);
    AppText.current = text;
    // Flutter's own words (a date picker, the menu of a text field) are in the same language where Flutter has it, else English.
    final parts = text.language.split('-');
    final locale = Locale(parts.first);
    return AppWordsScope(
      words: text,
      child: ShellWordsScope(
        words: text.shell,
        child: Localizations.override(
          context: context,
          locale: GlobalMaterialLocalizations.delegate.isSupported(locale) ? locale : const Locale(baseLanguage),
          delegates: GlobalMaterialLocalizations.delegates,
          child: widget.child,
        ),
      ),
    );
  }
}

/// A named symbol, as the look draws it: the icon of [baseSymbols] where the look's words say nothing that can be drawn.
class SymbolIcon extends StatelessWidget {
  const SymbolIcon(this.name, {super.key, this.size, this.color});

  final String name;
  final double? size;
  final Color? color;

  @override
  Widget build(BuildContext context) => AppSymbol(name, icon: baseSymbols[name] ?? Icons.crop_square, size: size, color: color);
}

extension AppTextContext on BuildContext {
  /// The text [key] names in the look and language in force.
  String t(String key, [Map<String, Object?> args = const {}]) => AppText.of(this)(key, args);
}
