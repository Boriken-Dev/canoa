// Draws the gallery to files, in Flutter's own Roboto: from the root, `flutter test tool/gallery/pictures.dart` writes the pictures of the
// README to docs/gallery/. With CANEY_GALLERY_ALL=<folder> it writes every entry there instead, in six looks.
// ignore_for_file: avoid_relative_lib_imports, as the root's packages do not name this app
import 'dart:io';
import 'dart:ui' as ui;

import 'package:caney/caney.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'lib/entry.dart';
import 'lib/gallery.dart';

Future<void> _loadFonts() async {
  final cache = '${Platform.environment['FLUTTER_ROOT']}/bin/cache';
  final fonts = '$cache/artifacts/material_fonts';
  final mono =
      '$cache/dart-sdk/bin/resources/devtools/assets/packages/devtools_app_shared/fonts/Roboto_Mono';
  for (final (family, files) in [
    (
      'Roboto',
      [
        for (final weight in ['Regular', 'Medium', 'Bold'])
          '$fonts/Roboto-$weight.ttf',
      ],
    ),
    ('MaterialIcons', ['$fonts/MaterialIcons-Regular.otf']),
    ('monospace', ['$mono/RobotoMono-Regular.ttf']),
  ]) {
    final loader = FontLoader(family);
    for (final file in files) {
      final bytes = File(file).readAsBytesSync();
      loader.addFont(Future.value(ByteData.sublistView(bytes)));
    }
    await loader.load();
  }
}

/// Draws [child] in a window of [size] and writes it to [path].
Future<void> _picture(
  WidgetTester tester,
  String path,
  Size size,
  Widget child, {
  double scale = 2,
  double text = 1,
  Future<void> Function()? then,
}) async {
  // A desktop's sizes, in the one font there is.
  debugDefaultTargetPlatformOverride = TargetPlatform.linux;
  debugDisableShadows = false;
  tester.view
    ..devicePixelRatio = scale
    ..physicalSize = size * scale;
  addTearDown(tester.view.reset);
  tester.platformDispatcher.textScaleFactorTestValue = text;
  addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
  final key = GlobalKey();
  await tester.pumpWidget(
    RepaintBoundary(key: key, child: WindowsHost.wrap(child)),
  );
  await tester.pumpAndSettle();
  await then?.call();
  // A grid's image is made outside of the test's clock.
  await tester.runAsync(
    () => Future<void>.delayed(const Duration(milliseconds: 60)),
  );
  await tester.pumpAndSettle();
  await tester.runAsync(() async {
    final boundary =
        key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
    final image = await boundary.toImage(pixelRatio: scale);
    final bytes = await image.toByteData(format: ui.ImageByteFormat.png);
    image.dispose();
    File(path)
      ..parent.createSync(recursive: true)
      ..writeAsBytesSync(bytes!.buffer.asUint8List());
  });
  expect(tester.takeException(), isNull);
  await tester.pumpWidget(const SizedBox());
  await tester.pump(const Duration(minutes: 1));
  debugDisableShadows = true;
  debugDefaultTargetPlatformOverride = null;
}

Widget _app(Widget home, {bool dark = false}) => MaterialApp(
  debugShowCheckedModeBanner: false,
  theme: themeOf(dark: dark),
  home: home,
);

void main() {
  setUpAll(_loadFonts);

  final entries = {
    for (final group in galleryGroups)
      for (final entry in group.entries) entry.id: entry,
  };

  if (Platform.environment['CANEY_GALLERY_ALL'] case final folder?) {
    for (final entry in entries.values) {
      testWidgets(entry.id, (tester) async {
        for (final (name, look, size, text) in [
          ('light', const StageLook(), entry.size, 1.0),
          ('dark', const StageLook(dark: true), entry.size, 1.0),
          (
            'finger_rtl',
            const StageLook(finger: true, rtl: true),
            entry.size,
            1.0,
          ),
          ('narrow', const StageLook(finger: true), const Size(390, 700), 1.0),
          ('large_text', const StageLook(), entry.size * 1.6, 2.0),
          (
            'narrow_large_text',
            const StageLook(finger: true, dark: true),
            const Size(390, 900),
            2.0,
          ),
        ]) {
          await _picture(
            tester,
            '$folder/${entry.id}_$name.png',
            size,
            _app(Stage(entry: entry, look: look)),
            scale: 1,
            text: text,
          );
        }
      });
    }
    testWidgets('gallery', (tester) async {
      await _picture(
        tester,
        '$folder/gallery.png',
        const Size(1280, 860),
        Gallery(
          code: (group) async =>
              File('tool/gallery/lib/entries/$group.dart').readAsStringSync(),
        ),
        scale: 1,
      );
    });
    return;
  }

  // Each a few entries as an app has them, at twice their size: README.md shows them at their own.
  final scenes = <String, (Size, Widget)>{
    'frame': (const Size(1200, 680), Stage(entry: entries['frame']!)),
    'panels': (
      const Size(1200, 640),
      Stage(entry: entries['panels']!, look: const StageLook(dark: true)),
    ),
    'phone': (
      const Size(1200, 680),
      _Side(
        children: [
          for (final (id, dark) in [
            ('frame', false),
            ('settings', true),
            ('screen', false),
          ])
            _Card(
              size: const Size(360, 632),
              child: Stage(
                entry: entries[id]!,
                look: StageLook(dark: dark, finger: true),
              ),
            ),
        ],
      ),
    ),
    'pieces': (
      const Size(1200, 1068),
      Column(
        children: [
          _Side(
            children: [
              _Card(
                size: const Size(1152, 166),
                child: Stage(entry: entries['table']!),
              ),
            ],
          ),
          Expanded(
            child: _Side(
              top: 0,
              children: [
                for (final (dark, cards) in [
                  (
                    false,
                    [
                      ('settings', 374.0),
                      ('shortcuts', 230.0),
                      ('segments', 178.0),
                    ],
                  ),
                  (true, [('palette', 392.0), ('notices', 414.0)]),
                ])
                  Column(
                    spacing: 24,
                    children: [
                      for (final (id, height) in cards)
                        _Card(
                          size: Size(564, height),
                          child: Stage(
                            entry: entries[id]!,
                            look: StageLook(dark: dark),
                          ),
                        ),
                    ],
                  ),
              ],
            ),
          ),
        ],
      ),
    ),
    'plots': (
      const Size(1200, 368),
      _Side(
        children: [
          _Card(
            size: const Size(564, 320),
            child: Stage(entry: entries['grid']!),
          ),
          _Card(
            size: const Size(564, 320),
            child: Stage(
              entry: entries['series']!,
              look: const StageLook(dark: true),
            ),
          ),
        ],
      ),
    ),
    'markdown': (
      const Size(1200, 668),
      _Side(
        children: [
          _Card(
            size: const Size(564, 620),
            child: Stage(entry: entries['reader']!),
          ),
          _Card(
            size: const Size(564, 620),
            child: Stage(
              entry: entries['code_block']!,
              look: const StageLook(dark: true),
            ),
          ),
        ],
      ),
    ),
    'sign_in': (
      const Size(1200, 680),
      Stage(entry: entries['screen']!, look: const StageLook(dark: true)),
    ),
  };
  for (final MapEntry(key: name, value: (size, scene)) in scenes.entries) {
    testWidgets(name, (tester) async {
      await _picture(
        tester,
        'docs/gallery/$name.png',
        size,
        _app(scene),
        then: () async {
          // On a phone the open panel has the whole window.
          if (name != 'phone') return;
          await tester.tap(find.byTooltip(const ShellWords().panelClose));
          await tester.pumpAndSettle();
        },
      );
    });
  }
}

/// Entries beside each other on a ground of their own.
class _Side extends StatelessWidget {
  const _Side({required this.children, this.top = 24});

  final List<Widget> children;
  final double top;

  @override
  Widget build(BuildContext context) => ColoredBox(
    color: const Color(0xFFDFE3EA),
    child: Row(
      mainAxisAlignment: MainAxisAlignment.center,
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: 24,
      children: [
        for (final child in children)
          Padding(
            padding: EdgeInsets.only(top: top, bottom: 24),
            child: child,
          ),
      ],
    ),
  );
}

class _Card extends StatelessWidget {
  const _Card({required this.size, required this.child});

  final Size size;
  final Widget child;

  @override
  Widget build(BuildContext context) => SizedBox.fromSize(
    size: size,
    child: ClipRRect(borderRadius: BorderRadius.circular(12), child: child),
  );
}
