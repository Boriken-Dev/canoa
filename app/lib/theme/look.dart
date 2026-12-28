import 'package:caney/appearance.dart' show AppLook, LookSide, WordPack;
import 'package:caney/look.dart';
import 'package:caney/shell.dart' show ShellLook;
export 'package:caney/appearance.dart' show AppLook;
export 'package:caney/look.dart' show LookTokens;
export 'package:caney/shell.dart' show ShellLook;

import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart';
import 'package:material_ui/material_ui.dart';

import '../brand.dart';
import '../highlight/highlighted.dart' show codeSpansFor;
import 'vendor_looks.dart';

/// The ids of the looks the app carries itself. Every other is one the host lists (`looks/list`, from the agents it loaded) or one
/// a config names that it does not, which draws as Canoa's look and is kept as written.
const canoaLookId = 'canoa';
const terminalLookId = 'terminal';

/// The terminal family's name, the same in every language.
const _terminalName = 'Terminal';

final RegExp _lookId = RegExp(r'^[a-z0-9][a-z0-9_-]{0,63}$');

/// Whether [name] can be a look's id in canoa.cfg or in a host's document.
bool isLookId(String name) => _lookId.hasMatch(name);

/// The font code and terminal lines are drawn in.
const String monospaceFont = 'monospace';

/// The words and symbols the theme's look sets in place of the app's; [pack] is null when it draws the app's own.
@immutable
final class LookWords extends ThemeExtension<LookWords> {
  const LookWords(this.pack);

  final WordPack? pack;

  @override
  LookWords copyWith() => this;

  @override
  LookWords lerp(LookWords? other, double t) => other == null || t < 0.5 ? this : other;
}

/// The conversation's colours a look sets apart from the shell's.
typedef ChatTokens = ({Color user, Color notice, Color added, Color removed, Color code});

Color _hairline(Color muted, Color page) => Color.alphaBlend(muted.withValues(alpha: 0.3), page);

/// The colour a brand file spells `#RRGGBB`.
Color brandColor(String hex) => Color(0xFF000000 | int.parse(hex.substring(1), radix: 16));

const _darkOnAccent = Color(0xFF241707);

/// The text on [accent]: white or the look's dark brown, whichever has the greater contrast against it.
Color onAccentFor(Color accent) {
  double contrast(Color other) {
    final a = accent.computeLuminance() + 0.05, b = other.computeLuminance() + 0.05;
    return a > b ? a / b : b / a;
  }

  const white = Color(0xFFFFFFFF);
  return contrast(white) >= contrast(_darkOnAccent) ? white : _darkOnAccent;
}

/// One side of a look from its values. Every token is set here, so none of caney's defaults stands in for one of Canoa's: [gap] and
/// [padding] are the conversation's spacing, the rail is 56 wide with icons alone and [railWidth] with labels or its index, and the
/// bar is a toolbar's height.
LookSide _side({
  required Color page,
  required Color rail,
  required Color bar,
  required Color selected,
  required Color surface,
  required Color raised,
  required Color border,
  required Color text,
  required Color muted,
  required Color accent,
  required Color onAccent,
  required Color success,
  required Color warning,
  required Color danger,
  required double radius,
  required double controlRadius,
  required double railWidth,
  double gap = 22,
  double padding = 12,
  VisualDensity density = VisualDensity.standard,
}) => LookSide(
  tokens: LookTokens(
    bg: page, surface: surface, raised: raised, border: border, text: text, muted: muted, accent: accent, onAccent: onAccent,
    success: success, warning: warning, danger: danger, radius: radius, controlRadius: controlRadius, gap: gap, padding: padding,
    density: density,
  ),
  shell: ShellLook(rail: rail, bar: bar, selected: selected, onSelected: text, iconRailWidth: 56, railWidth: railWidth, barHeight: kToolbarHeight),
);

/// Canoa's side in [brightness], drawn with [accent]: the warm page and bars are the look's own, and the accent (buttons, links,
/// focus, the current tab) and the text on it are the build's.
LookSide canoaSide(Brightness brightness, Color accent) => brightness == Brightness.dark
    ? _side(
        page: const Color(0xFF262523), rail: const Color(0xFF1C1B19), bar: const Color(0xFF232220),
        selected: const Color(0xFF3A3733), surface: const Color(0xFF2E2C29), raised: const Color(0xFF302E2B),
        border: _hairline(const Color(0xFFB3AEA5), const Color(0xFF262523)), text: const Color(0xFFEDE8DE), muted: const Color(0xFFB3AEA5),
        accent: accent, onAccent: onAccentFor(accent),
        success: const Color(0xFF7FC48A), warning: const Color(0xFFE2B455), danger: const Color(0xFFEA8F85),
        radius: 12, controlRadius: 8, railWidth: 260,
      )
    : _side(
        page: const Color(0xFFFFFDF8), rail: const Color(0xFFF1EDE4), bar: const Color(0xFFFAF7F1),
        selected: const Color(0xFFE4DDCE), surface: const Color(0xFFF6F2E9), raised: const Color(0xFFFFFFFF),
        border: _hairline(const Color(0xFF6A6358), const Color(0xFFFFFDF8)), text: const Color(0xFF2B2822), muted: const Color(0xFF6A6358),
        accent: accent, onAccent: onAccentFor(accent),
        success: const Color(0xFF276B37), warning: const Color(0xFF8A5A00), danger: const Color(0xFFB3261E),
        radius: 12, controlRadius: 8, railWidth: 260,
      );

/// The conversation's colours of Canoa's look, which a host's look takes where its document names none.
ChatTokens canoaChat(Brightness brightness) => brightness == Brightness.dark
    ? (user: const Color(0xFF34322E), notice: const Color(0xFF2E2C29), added: const Color(0xFF2F4A34), removed: const Color(0xFF5C3030), code: const Color(0xFF1B1A18))
    : (user: const Color(0xFFEDE7DA), notice: const Color(0xFFEDE8DE), added: const Color(0xFFC6E9CB), removed: const Color(0xFFF6D6D3), code: const Color(0xFFF1ECE2));

ChatTokens _terminalChat(Brightness brightness) => brightness == Brightness.dark
    ? (user: const Color(0xFF0A0B0A), notice: const Color(0xFF161A16), added: const Color(0xFF173A1C), removed: const Color(0xFF45201F), code: const Color(0xFF111311))
    : (user: const Color(0xFFF8F9F6), notice: const Color(0xFFE6E9E2), added: const Color(0xFFC8EBCB), removed: const Color(0xFFF4D5D3), code: const Color(0xFFEDEFEA));

/// A look of this app's: caney's [AppLook], whose theme is drawn as this app draws it, with the conversation's colours [chat] and at
/// [density]. A [terminal] one draws the conversation as monospace lines. The brand's accent is in the sides already, so caney's own
/// branding, which would move it where it reads less, leaves them.
AppLook appLook({
  required String id,
  required String label,
  required LookSide light,
  required LookSide dark,
  required ChatTokens Function(Brightness brightness) chat,
  bool terminal = false,
  WordPack? words,
  ChatDensity density = ChatDensity.normal,
}) => AppLook(
  id: id,
  label: label,
  light: light,
  dark: dark,
  words: words,
  brandable: false,
  refine: (theme, brightness, {required highContrast}) =>
      _theme(theme, brightness, chat(brightness), terminal: terminal, words: words, density: density),
);

final Map<ChatDensity, List<AppLook>> _builtIn = {};

/// The looks the app carries itself, in the order a person is offered them, drawn at [density].
List<AppLook> builtInLooks([ChatDensity density = ChatDensity.normal]) => _builtIn[density] ??= List.unmodifiable([
  appLook(
    id: canoaLookId,
    label: Brand.name,
    // The accents are the build's (`Brand`), which are the shipped amber ones when the brand file names none.
    light: canoaSide(Brightness.light, brandColor(Brand.accentHex)),
    dark: canoaSide(Brightness.dark, brandColor(Brand.accentOnDarkHex)),
    chat: canoaChat,
    density: density,
  ),
  appLook(
    id: terminalLookId,
    label: _terminalName,
    light: _side(
      page: const Color(0xFFF8F9F6), rail: const Color(0xFFE9EBE6), bar: const Color(0xFFF0F2ED),
      selected: const Color(0xFFD3DBCD), surface: const Color(0xFFEDEFEA), raised: const Color(0xFFFFFFFF),
      border: _hairline(const Color(0xFF58665A), const Color(0xFFF8F9F6)), text: const Color(0xFF1B241C), muted: const Color(0xFF58665A),
      accent: const Color(0xFF1F6B2A), onAccent: const Color(0xFFFFFFFF),
      success: const Color(0xFF1F6B2A), warning: const Color(0xFF7A5A00), danger: const Color(0xFFB3261E),
      radius: 2, controlRadius: 2, railWidth: 220, gap: 6, padding: 4, density: VisualDensity.compact,
    ),
    dark: _side(
      page: const Color(0xFF0A0B0A), rail: const Color(0xFF0E0F0E), bar: const Color(0xFF121412),
      selected: const Color(0xFF243024), surface: const Color(0xFF111311), raised: const Color(0xFF131613),
      border: _hairline(const Color(0xFF8DA08D), const Color(0xFF0A0B0A)), text: const Color(0xFFD3E2D3), muted: const Color(0xFF8DA08D),
      accent: const Color(0xFF7FD67F), onAccent: const Color(0xFF04140A),
      success: const Color(0xFF7FD67F), warning: const Color(0xFFE0C060), danger: const Color(0xFFF08A82),
      radius: 2, controlRadius: 2, railWidth: 220, gap: 6, padding: 4, density: VisualDensity.compact,
    ),
    chat: _terminalChat,
    terminal: true,
    density: density,
  ),
]);

/// Canoa's own look and the terminal's, at the usual detail.
AppLook get canoaLook => builtInLooks().first;
AppLook get terminalLook => builtInLooks()[1];

/// Every look the app can draw: the built-in ones, then the host's ([vendorLooks]). The same list until the host's answer changes.
List<AppLook> appLooks([ChatDensity density = ChatDensity.normal]) => vendorLooks.withBuiltIn(density);

/// The look [id] names; Canoa's for a family the host has not listed.
AppLook lookNamed(String id, {ChatDensity density = ChatDensity.normal}) {
  final looks = appLooks(density);
  return looks.firstWhere((look) => look.id == id, orElse: () => looks.first);
}

/// The conversation's colours and sizes in a look: bubbles on a warm page, or a terminal's monospace lines.
ChatLook _chatLook(LookTokens look, ColorScheme scheme, ChatTokens tokens, {required bool terminal, required ChatDensity density}) {
  final (:user, :notice, :added, :removed, :code) = tokens;
  final chat = ChatLook(
    bg: look.bg,
    surface: look.bg,
    raised: look.raised,
    text: scheme.onSurface,
    muted: look.muted,
    accent: look.accent,
    border: look.border,
    success: Colors.green.shade400,
    warning: scheme.tertiary,
    danger: scheme.error,
    user: user,
    agent: look.bg,
    notice: notice,
    composer: look.raised,
    code: code,
    added: added,
    removed: removed,
    messageWidth: terminal ? 1100 : 780,
    gap: look.gap,
    padding: look.padding,
    radius: terminal ? 2 : 12,
    bodySize: terminal ? 13 : 16,
    density: density,
    codeFont: monospaceFont,
    agentInBubble: false,
    userToTheRight: !terminal,
    monospace: terminal,
    userPrefix: terminal ? '> ' : null,
  );
  // The colours come from the look itself, so each look and brightness draws code in its own.
  return chat.copyWith(codeSpans: codeSpansFor(chat));
}

/// The colour scheme the tokens make, so a widget reading `colorScheme` draws in the look and not in a seeded palette.
ColorScheme _schemeFor(LookTokens look, ShellLook shell, Brightness brightness) => ColorScheme.fromSeed(seedColor: look.accent, brightness: brightness).copyWith(
  primary: look.accent,
  onPrimary: look.onAccent,
  primaryContainer: shell.selected,
  onPrimaryContainer: look.text,
  secondary: look.accent,
  onSecondary: look.onAccent,
  secondaryContainer: shell.selected,
  onSecondaryContainer: look.text,
  tertiary: look.warning,
  error: look.danger,
  onError: brightness == Brightness.dark ? const Color(0xFF1A0705) : const Color(0xFFFFFFFF),
  surface: look.bg,
  onSurface: look.text,
  onSurfaceVariant: look.muted,
  surfaceContainerLowest: look.bg,
  surfaceContainerLow: shell.rail,
  surfaceContainer: look.surface,
  surfaceContainerHigh: look.raised,
  surfaceContainerHighest: shell.selected,
  outline: look.muted,
  outlineVariant: look.border,
  surfaceTint: Colors.transparent,
);

/// Component themes drawn from the tokens: fields, buttons, segmented buttons, tabs, menus, dialogs, cards and list rows.
ThemeData _components(ThemeData base, LookTokens look, ShellLook shell, ColorScheme scheme) {
  final control = RoundedRectangleBorder(borderRadius: BorderRadius.circular(look.controlRadius));
  final card = RoundedRectangleBorder(borderRadius: BorderRadius.circular(look.radius), side: BorderSide(color: look.border));
  final menu = RoundedRectangleBorder(borderRadius: BorderRadius.circular(look.controlRadius), side: BorderSide(color: look.border));
  OutlineInputBorder field(Color color, [double width = 1]) =>
      OutlineInputBorder(borderRadius: BorderRadius.circular(look.controlRadius), borderSide: BorderSide(color: color, width: width));
  final menuStyle = MenuStyle(
    backgroundColor: WidgetStatePropertyAll(look.raised),
    surfaceTintColor: const WidgetStatePropertyAll(Colors.transparent),
    shape: WidgetStatePropertyAll(menu),
    elevation: const WidgetStatePropertyAll(3),
  );
  return base.copyWith(
    dividerColor: look.border,
    dividerTheme: DividerThemeData(color: look.border, space: 1, thickness: 1),
    focusColor: look.accent.withValues(alpha: 0.18),
    inputDecorationTheme: InputDecorationTheme(
      filled: true,
      fillColor: look.raised,
      isDense: true,
      border: field(look.border),
      enabledBorder: field(look.border),
      focusedBorder: field(look.accent, 2),
      errorBorder: field(look.danger),
      focusedErrorBorder: field(look.danger, 2),
      disabledBorder: field(look.border.withValues(alpha: 0.5)),
      labelStyle: TextStyle(color: look.muted),
      hintStyle: TextStyle(color: look.muted),
      helperStyle: TextStyle(color: look.muted),
      errorStyle: TextStyle(color: look.danger),
    ),
    filledButtonTheme: FilledButtonThemeData(style: FilledButton.styleFrom(
      backgroundColor: look.accent, foregroundColor: look.onAccent, disabledBackgroundColor: shell.selected,
      disabledForegroundColor: look.muted, shape: control, elevation: 0)),
    elevatedButtonTheme: ElevatedButtonThemeData(style: ElevatedButton.styleFrom(
      backgroundColor: look.raised, foregroundColor: look.text, surfaceTintColor: Colors.transparent, shape: control, elevation: 0,
      side: BorderSide(color: look.border))),
    outlinedButtonTheme: OutlinedButtonThemeData(style: OutlinedButton.styleFrom(
      foregroundColor: look.text, shape: control, side: BorderSide(color: look.border))),
    textButtonTheme: TextButtonThemeData(style: TextButton.styleFrom(foregroundColor: look.accent, shape: control)),
    iconButtonTheme: IconButtonThemeData(style: IconButton.styleFrom(foregroundColor: look.muted, shape: control)),
    segmentedButtonTheme: SegmentedButtonThemeData(style: ButtonStyle(
      shape: WidgetStatePropertyAll(control),
      side: WidgetStatePropertyAll(BorderSide(color: look.border)),
      backgroundColor: WidgetStateProperty.resolveWith((states) => states.contains(WidgetState.selected) ? shell.selected : Colors.transparent),
      foregroundColor: WidgetStateProperty.resolveWith((states) => states.contains(WidgetState.selected) ? look.text : look.muted),
      iconColor: WidgetStateProperty.resolveWith((states) => states.contains(WidgetState.selected) ? look.accent : look.muted),
    )),
    tabBarTheme: TabBarThemeData(
      labelColor: look.text,
      unselectedLabelColor: look.muted,
      indicatorColor: look.accent,
      dividerColor: look.border,
      indicatorSize: TabBarIndicatorSize.label,
    ),
    menuTheme: MenuThemeData(style: menuStyle),
    popupMenuTheme: PopupMenuThemeData(color: look.raised, surfaceTintColor: Colors.transparent, shape: menu, elevation: 3),
    dropdownMenuTheme: DropdownMenuThemeData(menuStyle: menuStyle),
    menuButtonTheme: MenuButtonThemeData(style: ButtonStyle(
      foregroundColor: WidgetStatePropertyAll(look.text),
      overlayColor: WidgetStatePropertyAll(shell.selected.withValues(alpha: 0.6)),
    )),
    dialogTheme: DialogThemeData(backgroundColor: look.surface, surfaceTintColor: Colors.transparent, shape: card, elevation: 6),
    bottomSheetTheme: BottomSheetThemeData(
      backgroundColor: look.surface, surfaceTintColor: Colors.transparent,
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.vertical(top: Radius.circular(look.radius)))),
    cardTheme: CardThemeData(color: look.surface, surfaceTintColor: Colors.transparent, shape: card, elevation: 0, margin: EdgeInsets.zero),
    listTileTheme: ListTileThemeData(
      shape: control,
      selectedColor: look.text,
      iconColor: look.muted,
      textColor: look.text,
    ),
    expansionTileTheme: ExpansionTileThemeData(iconColor: look.muted, collapsedIconColor: look.muted, textColor: look.text, collapsedTextColor: look.text),
    switchTheme: SwitchThemeData(
      thumbColor: WidgetStateProperty.resolveWith((states) => states.contains(WidgetState.selected) ? look.onAccent : look.muted),
      trackColor: WidgetStateProperty.resolveWith((states) => states.contains(WidgetState.selected) ? look.accent : shell.selected),
      trackOutlineColor: WidgetStateProperty.resolveWith((states) => states.contains(WidgetState.selected) ? look.accent : look.border),
    ),
    checkboxTheme: CheckboxThemeData(
      fillColor: WidgetStateProperty.resolveWith((states) => states.contains(WidgetState.selected) ? look.accent : Colors.transparent),
      checkColor: WidgetStatePropertyAll(look.onAccent),
      side: BorderSide(color: look.muted, width: 1.5),
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(look.controlRadius / 2)),
    ),
    radioTheme: RadioThemeData(fillColor: WidgetStateProperty.resolveWith((states) => states.contains(WidgetState.selected) ? look.accent : look.muted)),
    chipTheme: ChipThemeData(
      backgroundColor: Colors.transparent,
      selectedColor: shell.selected,
      side: BorderSide(color: look.border),
      shape: control,
      labelStyle: base.textTheme.labelLarge?.copyWith(color: look.text),
      checkmarkColor: look.accent,
    ),
    tooltipTheme: TooltipThemeData(
      decoration: BoxDecoration(color: look.raised, borderRadius: BorderRadius.circular(look.controlRadius), border: Border.all(color: look.border)),
      textStyle: base.textTheme.bodySmall?.copyWith(color: look.text),
    ),
    progressIndicatorTheme: ProgressIndicatorThemeData(color: look.accent, linearTrackColor: shell.selected),
    textSelectionTheme: TextSelectionThemeData(cursorColor: look.accent, selectionColor: look.accent.withValues(alpha: 0.3)),
    scrollbarTheme: ScrollbarThemeData(thumbColor: WidgetStatePropertyAll(look.muted.withValues(alpha: 0.5))),
    appBarTheme: AppBarTheme(
      backgroundColor: shell.bar, foregroundColor: look.text, surfaceTintColor: Colors.transparent, elevation: 0, scrolledUnderElevation: 0),
  );
}

/// The app's theme from the one caney made of a side: its tokens and shell kept as its extensions, with the app's colour scheme,
/// component themes, conversation look and words.
ThemeData _theme(ThemeData caney, Brightness brightness, ChatTokens tokens, {required bool terminal, required WordPack? words, required ChatDensity density}) {
  final look = caney.extension<LookTokens>()!;
  // A side row reads as the body text: its title in the body's size, its second line in the text's own colour.
  final shell = caney.extension<ShellLook>()!.copyWith(
    sideTitle: const TextStyle(fontSize: 14, height: 1.43, letterSpacing: .25), sideSubtitle: TextStyle(color: look.text));
  // Material's widgets keep the density the look names; caney's tabs, buttons and bars follow the platform's where the look names none: a
  // pointer's, which is lower, on a desktop, and a finger's on a phone.
  final pieces = look.density == VisualDensity.standard ? look.copyWith(density: VisualDensity.adaptivePlatformDensity) : look;
  final scheme = _schemeFor(look, shell, brightness);
  final chat = _chatLook(look, scheme, tokens, terminal: terminal, density: density);
  final base = ThemeData(
    useMaterial3: true,
    brightness: brightness,
    colorScheme: scheme,
    scaffoldBackgroundColor: chat.bg,
    fontFamily: chat.monospace ? monospaceFont : null,
    visualDensity: look.density,
    extensions: [
      for (final each in caney.extensions.values)
        if (each is! LookTokens && each is! ShellLook) each,
      pieces,
      shell,
      chat,
      LookWords(words),
    ],
  );
  return _components(base, look, shell, scheme);
}

extension CanoaLookOf on BuildContext {
  /// The tokens every surface draws with: the page, a card, the borders, the accent and what a state reads as.
  LookTokens get look => Theme.of(this).extension<LookTokens>() ?? canoaLook.dark.tokens;

  /// The shell's grounds and sizes: the rail and its index, the bars, the row selected.
  ShellLook get shellLook => Theme.of(this).extension<ShellLook>() ?? canoaLook.dark.shellLook;
}
