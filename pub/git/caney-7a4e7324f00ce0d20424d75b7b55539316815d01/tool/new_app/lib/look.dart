import 'package:caney/look.dart';
import 'package:caney/shell.dart';
import 'package:material_ui/material_ui.dart';

/// The app's colour. For more of a look of its own, change the tokens below: every widget of caney draws with them.
const seed = Color(0xFF2F5D8A);

ThemeData lookOf(Brightness brightness) {
  final scheme = ColorScheme.fromSeed(seedColor: seed, brightness: brightness);
  final tokens = LookTokens.fromScheme(scheme);
  return ThemeData(
    colorScheme: scheme,
    visualDensity: tokens.density,
    extensions: [tokens, ShellLook.fromLook(tokens)],
  );
}
