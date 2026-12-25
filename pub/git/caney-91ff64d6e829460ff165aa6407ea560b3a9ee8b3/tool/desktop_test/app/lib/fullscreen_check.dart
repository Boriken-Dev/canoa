// With CANEY_DESKTOP_FULLSCREEN set to a folder: the main window (made in Dart, so CANEY_DESKTOP_MAIN=dart where the runner makes one)
// and a second window each go full screen for a second and back, asked through `WindowFullscreen`, and what each said is written to
// `fullscreen.txt` there. The screen is covered while it runs: about two seconds a window.
import 'dart:io';
import 'dart:ui' show FlutterView;

import 'package:caney/caney.dart';
import 'package:flutter/widgets.dart';

final class _Face extends StatefulWidget {
  const _Face(this.name, this.faces);

  final String name;
  final Map<String, _FaceState> faces;

  @override
  State<_Face> createState() => _FaceState();
}

final class _FaceState extends State<_Face> {
  WindowFullscreen? fullscreen;
  final heard = <bool>[];

  AppWindows get windows => AppWindows.of(context);
  Size get size => MediaQuery.sizeOf(context);
  FlutterView get view => View.of(context);

  void _hear() {
    heard.add(fullscreen!.value);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (fullscreen == null) {
      fullscreen = WindowFullscreen.of(context)?..addListener(_hear);
      widget.faces[widget.name] = this;
    }
  }

  @override
  void dispose() {
    fullscreen?.removeListener(_hear);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ColoredBox(
    color: const Color(0xFF204060),
    child: Center(
      child: Text(
        'caney full screen check: ${widget.name}',
        textDirection: TextDirection.ltr,
      ),
    ),
  );
}

final _faces = <String, _FaceState>{};

String _shown(Size size) =>
    '${size.width.toStringAsFixed(1)} x ${size.height.toStringAsFixed(1)}';

/// The app of this check, in place of the panels.
Widget fullscreenApp() => _Face('main', _faces);

Future<void> runFullscreenCheck(String folder) async {
  final lines = <String>[];
  var failed = false;
  void check(String what, bool ok, [String detail = '']) {
    failed |= !ok;
    lines.add(
      '${ok ? 'pass' : 'FAIL'} $what${detail.isEmpty ? '' : ' ($detail)'}',
    );
  }

  Future<bool> until(bool Function() test) async {
    for (var i = 0; i < 60; i++) {
      if (test()) return true;
      await Future<void>.delayed(const Duration(milliseconds: 50));
    }
    return test();
  }

  await until(() => _faces.containsKey('main'));
  await Future<void>.delayed(const Duration(seconds: 1));
  _faces['main']!.windows.open(
    WindowRequest(
      kind: 'fullscreen',
      title: 'caney full screen check 2',
      size: const Size(500, 350),
      builder: (_) => _Face('second', _faces),
    ),
  );
  await until(() => _faces.containsKey('second'));
  await Future<void>.delayed(const Duration(seconds: 1));

  for (final name in ['main', 'second']) {
    final face = _faces[name];
    final fullscreen = face?.fullscreen;
    if (face == null || fullscreen == null) {
      check('$name: its window can be asked', false);
      continue;
    }
    final other = _faces[name == 'main' ? 'second' : 'main']?.fullscreen;
    Size size() => face.size;
    final view = face.view;
    final screen = view.display.size / view.devicePixelRatio;
    final before = size();
    check('$name: not full screen at first', !fullscreen.value, _shown(before));
    for (final display in [null, view.display]) {
      final how = display == null ? 'no display named' : 'its display named';
      face.heard.clear();
      fullscreen.request(true, display: display);
      await until(() => fullscreen.value && size().width >= screen.width - 1);
      // An animation, as macOS has one, ends before it is asked back.
      await Future<void>.delayed(const Duration(seconds: 1));
      check('$name, $how: full screen', fullscreen.value);
      check(
        '$name, $how: as large as the screen',
        (size().width - screen.width).abs() < 1.5 &&
            (size().height - screen.height).abs() < 60,
        '${_shown(size())} on ${_shown(screen)}',
      );
      check('$name, $how: the other window is not', !(other?.value ?? false));
      check('$name, $how: heard', '${face.heard}' == '[true]', '${face.heard}');
      fullscreen.request(false);
      await until(() => !fullscreen.value && size() == before);
      await Future<void>.delayed(const Duration(seconds: 1));
      check('$name, $how: back', !fullscreen.value);
      check(
        '$name, $how: its size as before',
        size() == before,
        _shown(size()),
      );
      check(
        '$name, $how: heard both',
        '${face.heard}' == '[true, false]',
        '${face.heard}',
      );
    }
  }
  await File('$folder/fullscreen.txt').writeAsString('${lines.join('\n')}\n');
  exit(failed ? 1 : 0);
}
