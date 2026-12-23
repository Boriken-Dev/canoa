// The built-in look draws with the build's accents, so a branded build needs no patch to its theme: the light look takes `accent`,
// the dark look `accent_on_dark`, and the text on each is the one that reads better on it. Without a definition the accents are the
// shipped amber ones (`test/brand_test.dart` checks they are the brand file's).
import 'package:canoa/brand.dart';
import 'package:canoa/theme/look.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

const _white = Color(0xFFFFFFFF);
const _brown = Color(0xFF241707);

void main() {
  test('a hex colour of a brand file is an opaque colour', () {
    expect(brandColor('#9A5B1E'), const Color(0xFF9A5B1E));
    expect(brandColor('#d9a066'), const Color(0xFFD9A066));
  });

  test('the text on an accent is white or the look\'s dark brown, whichever has the greater contrast', () {
    expect(onAccentFor(const Color(0xFF9A5B1E)), _white);
    expect(onAccentFor(const Color(0xFFD9A066)), _brown);
    expect(onAccentFor(const Color(0xFF000000)), _white);
    expect(onAccentFor(const Color(0xFFFFFFFF)), _brown);
    expect(onAccentFor(const Color(0xFF3D6DAF)), _white);
    expect(onAccentFor(const Color(0xFF8DB4EB)), _brown);
  });

  test('the look takes the accent it is given and keeps its page, text and states', () {
    for (final brightness in Brightness.values) {
      final shipped = canoaLookWith(brightness, brandColor(brightness == Brightness.dark ? '#D9A066' : '#9A5B1E'));
      final blue = canoaLookWith(brightness, const Color(0xFF3D6DAF));
      expect(blue.tokens.accent, const Color(0xFF3D6DAF));
      expect(blue.tokens.onAccent, onAccentFor(const Color(0xFF3D6DAF)));
      expect((blue.tokens.bg, blue.shell.rail, blue.tokens.text, blue.tokens.muted), (shipped.tokens.bg, shipped.shell.rail, shipped.tokens.text, shipped.tokens.muted));
      expect((blue.tokens.success, blue.tokens.warning, blue.tokens.danger), (shipped.tokens.success, shipped.tokens.warning, shipped.tokens.danger));
      expect(blue.canoa.id, LookId.canoa);
    }
  });

  test('the built-in look is drawn in the build\'s accents, light and dark', () {
    final light = lookFor(LookId.canoa, Brightness.light);
    final dark = lookFor(LookId.canoa, Brightness.dark);
    expect(light.tokens.accent, brandColor(Brand.accentHex));
    expect(dark.tokens.accent, brandColor(Brand.accentOnDarkHex));
    expect(light.tokens.onAccent, onAccentFor(light.tokens.accent));
    expect(dark.tokens.onAccent, onAccentFor(dark.tokens.accent));
    final theme = themeFor(LookId.canoa, Brightness.light);
    expect((theme.colorScheme.primary, theme.colorScheme.onPrimary), (light.tokens.accent, light.tokens.onAccent));
  });

  test('the shipped accents keep the shipped text colours', () {
    expect(canoaLookWith(Brightness.light, brandColor('#9A5B1E')).tokens.onAccent, _white);
    expect(canoaLookWith(Brightness.dark, brandColor('#D9A066')).tokens.onAccent, _brown);
  });

  test('the terminal look keeps its own accent whatever the brand', () {
    expect(lookFor(LookId.terminal, Brightness.dark).tokens.accent, const Color(0xFF7FD67F));
    expect(lookFor(LookId.terminal, Brightness.light).tokens.accent, const Color(0xFF1F6B2A));
  });
}
