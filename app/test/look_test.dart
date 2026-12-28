// The tokens every surface draws with: readable in each look and brightness, what the component themes take from them, and that the
// management pages name no colour of their own.
import 'dart:io';

import 'package:canoa/theme/look.dart';
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' show ChatLook;
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/vendor_looks_fixture.dart';
import 'fixtures/look_of.dart';

double _contrast(Color a, Color b) {
  final (hi, lo) = (a.computeLuminance(), b.computeLuminance());
  return ((hi > lo ? hi : lo) + 0.05) / ((hi > lo ? lo : hi) + 0.05);
}

void main() {
  final combos = [for (final id in allLooks) for (final brightness in Brightness.values) (id, brightness)];

  group('tokens', () {
    for (final (id, brightness) in combos) {
      final look = lookNamed(id).side(brightness);
      final name = '$id ${brightness.name}';

      test('$name: text, muted text, accent and states are readable on the page and the surfaces over it', () {
        for (final over in [look.tokens.bg, look.tokens.surface, look.tokens.raised, look.shellLook.rail]) {
          expect(_contrast(look.tokens.text, over), greaterThanOrEqualTo(7), reason: 'text on $over');
          expect(_contrast(look.tokens.muted, over), greaterThanOrEqualTo(4.5), reason: 'muted on $over');
          expect(_contrast(look.tokens.accent, over), greaterThanOrEqualTo(3), reason: 'accent on $over');
          for (final state in [look.tokens.success, look.tokens.warning, look.tokens.danger]) {
            expect(_contrast(state, over), greaterThanOrEqualTo(4.5), reason: '$state on $over');
          }
        }
        expect(_contrast(look.tokens.onAccent, look.tokens.accent), greaterThanOrEqualTo(4.5));
        expect(_contrast(look.tokens.text, look.shellLook.selected), greaterThanOrEqualTo(7), reason: 'the row selected');
      });

      test('$name: the theme carries the tokens in its scheme and its component themes', () {
        final theme = lookNamed(id).theme(brightness);
        expect(theme.extension<LookTokens>(), look.tokens);
        final shell = theme.extension<ShellLook>()!;
        expect((shell.rail, shell.bar, shell.selected), (look.shellLook.rail, look.shellLook.bar, look.shellLook.selected));
        final scheme = theme.colorScheme;
        expect((scheme.primary, scheme.onPrimary, scheme.error), (look.tokens.accent, look.tokens.onAccent, look.tokens.danger));
        expect((scheme.surface, scheme.onSurface, scheme.onSurfaceVariant), (look.tokens.bg, look.tokens.text, look.tokens.muted));

        final fields = theme.inputDecorationTheme;
        expect(fields.filled, isTrue);
        expect((fields.focusedBorder as OutlineInputBorder).borderSide.color, look.tokens.accent);
        expect((fields.enabledBorder as OutlineInputBorder).borderSide.color, look.tokens.border);
        expect((fields.border as OutlineInputBorder).borderRadius, BorderRadius.circular(look.tokens.controlRadius));

        expect(theme.filledButtonTheme.style!.backgroundColor!.resolve({}), look.tokens.accent);
        expect(theme.tabBarTheme.indicatorColor, look.tokens.accent);
        expect(theme.dialogTheme.backgroundColor, look.tokens.surface);
        expect(theme.cardTheme.color, look.tokens.surface);
        expect(theme.popupMenuTheme.color, look.tokens.raised);
        final selected = theme.segmentedButtonTheme.style!.backgroundColor!;
        expect(selected.resolve({WidgetState.selected}), look.shellLook.selected);
        expect(selected.resolve({}), Colors.transparent);
      });
    }

    test('the terminal look squares every corner the canoa look rounds', () {
      expect(terminalLook.side(Brightness.dark).tokens.radius, lessThan(canoaLook.side(Brightness.dark).tokens.radius));
      expect(terminalLook.side(Brightness.dark).tokens.controlRadius, lessThan(canoaLook.side(Brightness.dark).tokens.controlRadius));
    });

    // Each built-in family's values as Canoa draws them: caney's widgets read these, never the ones caney derives from a scheme.
    Color hairline(int muted, int page) => Color.alphaBlend(Color(muted).withValues(alpha: 0.3), Color(page));
    final builtIn = {
      (canoaLookId, Brightness.dark): (
        colours: [0xFF262523, 0xFF2E2C29, 0xFF302E2B, 0xFFEDE8DE, 0xFFB3AEA5, 0xFF7FC48A, 0xFFE2B455, 0xFFEA8F85],
        border: hairline(0xFFB3AEA5, 0xFF262523), grounds: [0xFF1C1B19, 0xFF232220, 0xFF3A3733],
        sizes: [12.0, 8.0, 22.0, 12.0, 260.0], density: VisualDensity.standard,
      ),
      (canoaLookId, Brightness.light): (
        colours: [0xFFFFFDF8, 0xFFF6F2E9, 0xFFFFFFFF, 0xFF2B2822, 0xFF6A6358, 0xFF276B37, 0xFF8A5A00, 0xFFB3261E],
        border: hairline(0xFF6A6358, 0xFFFFFDF8), grounds: [0xFFF1EDE4, 0xFFFAF7F1, 0xFFE4DDCE],
        sizes: [12.0, 8.0, 22.0, 12.0, 260.0], density: VisualDensity.standard,
      ),
      (terminalLookId, Brightness.dark): (
        colours: [0xFF0A0B0A, 0xFF111311, 0xFF131613, 0xFFD3E2D3, 0xFF8DA08D, 0xFF7FD67F, 0xFFE0C060, 0xFFF08A82],
        border: hairline(0xFF8DA08D, 0xFF0A0B0A), grounds: [0xFF0E0F0E, 0xFF121412, 0xFF243024],
        sizes: [2.0, 2.0, 6.0, 4.0, 220.0], density: VisualDensity.compact,
      ),
      (terminalLookId, Brightness.light): (
        colours: [0xFFF8F9F6, 0xFFEDEFEA, 0xFFFFFFFF, 0xFF1B241C, 0xFF58665A, 0xFF1F6B2A, 0xFF7A5A00, 0xFFB3261E],
        border: hairline(0xFF58665A, 0xFFF8F9F6), grounds: [0xFFE9EBE6, 0xFFF0F2ED, 0xFFD3DBCD],
        sizes: [2.0, 2.0, 6.0, 4.0, 220.0], density: VisualDensity.compact,
      ),
    };
    for (final MapEntry(key: (id, brightness), value: want) in builtIn.entries) {
      test('$id ${brightness.name}: the theme gives caney every token from Canoa\'s look', () {
        final theme = lookNamed(id).theme(brightness);
        final tokens = theme.extension<LookTokens>()!;
        final shell = theme.extension<ShellLook>()!;
        expect(lookOf(theme), id);
        expect(
          [tokens.bg, tokens.surface, tokens.raised, tokens.text, tokens.muted, tokens.success, tokens.warning, tokens.danger],
          [for (final colour in want.colours) Color(colour)],
        );
        expect(tokens.border, want.border);
        expect(tokens.accent, theme.colorScheme.primary);
        expect(tokens.onAccent, theme.colorScheme.onPrimary);
        expect([tokens.radius, tokens.controlRadius, tokens.gap, tokens.padding, shell.railWidth], want.sizes);
        expect(tokens.density, want.density);
        expect(theme.visualDensity, want.density);
        expect([shell.rail, shell.bar, shell.selected], [for (final colour in want.grounds) Color(colour)]);
        expect((shell.onSelected, shell.iconRailWidth, shell.barHeight), (tokens.text, 56, kToolbarHeight));
        expect(tokens, isNot(LookTokens.fromScheme(theme.colorScheme)), reason: 'caney\'s own derivation');
        expect(shell, isNot(ShellLook.fromLook(tokens)), reason: 'caney\'s own derivation');
        final chat = theme.extension<ChatLook>()!;
        expect((chat.bg, chat.gap, chat.padding), (tokens.bg, tokens.gap, tokens.padding));
      });
    }

    test('a family the host lists fills every token, and takes Canoa\'s for one its document lacks', () {
      final look = lookNamed(claudeLook).side(Brightness.dark);
      final canoa = canoaLook.side(Brightness.dark);
      final theme = lookNamed(claudeLook).theme(Brightness.dark);
      final drawn = theme.extension<LookTokens>()!;
      expect((drawn.bg, drawn.gap, drawn.padding, drawn.text), (look.tokens.bg, look.tokens.gap, look.tokens.padding, look.tokens.text), reason: 'the family\'s tokens, with the density the strips take from the platform');
      final shell = theme.extension<ShellLook>()!;
      expect((shell.rail, shell.bar, shell.selected, shell.railWidth), (look.shellLook.rail, look.shellLook.bar, look.shellLook.selected, look.shellLook.railWidth));
      expect((look.tokens.gap, look.tokens.padding, look.tokens.density), (canoa.tokens.gap, canoa.tokens.padding, canoa.tokens.density));
      expect((look.shellLook.iconRailWidth, look.shellLook.barHeight), (canoa.shellLook.iconRailWidth, canoa.shellLook.barHeight));
    });
  });

  group('no page names a colour of its own', () {
    // A colour comes from the theme; only a transparent one is spelled out, for a row that is not selected.
    final named = RegExp(r'\bColor\(|\bColors\.(?!transparent\b)\w+|\bCupertinoColors\.');
    for (final directory in ['settings', 'store', 'loadout', 'accounts', 'shell']) {
      test('lib/$directory', () {
        final found = <String>[];
        for (final file in Directory('lib/$directory').listSync(recursive: true).whereType<File>()) {
          if (!file.path.endsWith('.dart')) continue;
          final lines = file.readAsLinesSync();
          for (var i = 0; i < lines.length; i++) {
            if (named.hasMatch(lines[i])) found.add('${file.path}:${i + 1}');
          }
        }
        expect(found, isEmpty);
      });
    }
  });
}
