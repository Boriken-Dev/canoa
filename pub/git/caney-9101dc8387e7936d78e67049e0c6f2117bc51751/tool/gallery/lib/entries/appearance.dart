import 'package:caney/caney.dart';
import 'package:material_ui/material_ui.dart';

import '../entry.dart';

const appearanceEntries = [
  GalleryEntry(
    'appearance',
    'Appearance settings',
    widgets: {
      'AppearanceSettings',
      'AppearanceButton',
      'AppearanceBuilder',
      'AppWordsScope',
    },
    builder: appearance,
    size: Size(640, 520),
  ),
  GalleryEntry(
    'side_of',
    'The other side of a look',
    widgets: {'LookSideOf'},
    builder: sideOf,
    size: Size(480, 240),
  ),
  GalleryEntry(
    'scene',
    'A scene behind a place',
    widgets: {'LookScene', 'LookScenes'},
    builder: scene,
    size: Size(480, 240),
  ),
  GalleryEntry(
    'symbols',
    'Symbols by name',
    widgets: {'AppSymbol'},
    builder: symbols,
    size: Size(360, 160),
  ),
];

//> appearance
Widget appearance(BuildContext context) => const AppearanceExample();

class AppearanceExample extends StatefulWidget {
  const AppearanceExample({super.key});

  @override
  State<AppearanceExample> createState() => _AppearanceExampleState();
}

class _AppearanceExampleState extends State<AppearanceExample> {
  // An app gives its own words here. Empty tables offer caney's own words in both its languages.
  final _appearance = Appearance(
    looks: BasicLooks.all,
    words: const WordPack(strings: {'en': {}, 'es': {}}),
  );

  @override
  void dispose() {
    _appearance.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AppearanceBuilder(
    appearance: _appearance,
    builder: (context, look) {
      // An app gives all of `look` to its MaterialApp. Here the look stands on this page alone.
      final dark = switch (look.themeMode) {
        ThemeMode.system => Theme.of(context).brightness == Brightness.dark,
        final mode => mode == ThemeMode.dark,
      };
      return Theme(
        data: dark ? look.darkTheme : look.theme,
        child: Builder(
          builder: (context) => look.builder(
            context,
            Material(
              color: LookTokens.of(context).bg,
              child: SingleChildScrollView(
                padding: const EdgeInsets.all(12),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.end,
                  children: [
                    AppearanceButton(appearance: _appearance),
                    AppearanceSettings(appearance: _appearance),
                  ],
                ),
              ),
            ),
          ),
        ),
      );
    },
  );
}
//<

//> side_of
Widget sideOf(BuildContext context) => const LookSideOf(
  // Dark in a light look too, as a player is.
  brightness: Brightness.dark,
  child: Card(
    child: ListTile(
      leading: Icon(Icons.play_circle_outline),
      title: Text('Now playing'),
    ),
  ),
);
//<

//> scene
final _waves = AppLook(
  id: 'waves',
  label: 'Waves',
  light: BasicLooks.slate.light.copyWith(scene: _wave),
  dark: BasicLooks.slate.dark.copyWith(scene: _wave),
);

void _wave(Canvas canvas, Size size, String place, LookTokens tokens) {
  final paint = Paint()..color = tokens.accent.withValues(alpha: 0.18);
  for (var x = 0.0; x < size.width; x += 80) {
    canvas.drawCircle(Offset(x + 40, size.height), 48, paint);
  }
}

Widget scene(BuildContext context) => LookSideOf(
  look: _waves,
  child: const Column(
    children: [
      Card(
        child: LookScene(
          place: 'home',
          child: SizedBox(height: 80, child: Center(child: Text('Home'))),
        ),
      ),
      // Nothing is drawn behind a place while this says so.
      LookScenes(
        enabled: false,
        child: Card(
          child: LookScene(
            place: 'home',
            child: SizedBox(height: 80, child: Center(child: Text('Player'))),
          ),
        ),
      ),
    ],
  ),
);
//<

//> symbols
Widget symbols(BuildContext context) => AppWordsScope(
  words: AppWords(
    'en',
    app: const WordPack(
      symbols: {
        'prompt': WordSymbol.glyph(r'$'),
        'send': IconSymbol(Icons.send),
        'run': WordSymbol.like('send'),
      },
    ),
  ),
  child: const Row(
    mainAxisSize: MainAxisSize.min,
    spacing: 16,
    children: [
      AppSymbol('prompt'),
      AppSymbol('send', semanticsLabel: 'Send'),
      AppSymbol('run', semanticsLabel: 'Run'),
      AppSymbol('nothing'),
    ],
  ),
);
//<
