// With CANEY_DESKTOP_FULLSCREEN set to a folder: the main window (made in Dart, so CANEY_DESKTOP_MAIN=dart where the runner makes one)
// and a second window each go full screen for a second and back, asked through `WindowFullscreen`, and what each said is written to
// `fullscreen.txt` there. The screen is covered while it runs: about two seconds a window. With CANEY_DESKTOP_FULLSCREEN_SYSTEM set,
// each window is then put in and out by the system: its title is added to `asked.txt` there each time, for whoever runs the check
// to toggle its full screen (`check_linux.sh` does with sway). On macOS the runner does it, by the app's own View menu and by the
// window's green button (`CheckDriver.swift`), and the window's frame is read from AppKit (`check_macos.sh --only fullscreen`).
import 'dart:io';
import 'dart:ui' show FlutterView;

import 'package:caney/caney.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

const _drive = MethodChannel('caney_check/drive');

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

  final system =
      Platform.environment['CANEY_DESKTOP_FULLSCREEN_SYSTEM'] != null;
  // The change ends after the window says it: macOS animates it, and takes no other until then.
  Future<void> settled() async {
    await Future<void>.delayed(
      Duration(milliseconds: Platform.isMacOS ? 300 : 1000),
    );
    if (!Platform.isMacOS) return;
    for (var i = 0; i < 300; i++) {
      final moves = await _drive.invokeMapMethod<String, Object?>(
        'fullScreenMoves',
      );
      if (moves!['moving'] == 0) break;
      await Future<void>.delayed(const Duration(milliseconds: 50));
    }
    await Future<void>.delayed(const Duration(milliseconds: 200));
  }

  // The window's frame on the screen as AppKit has it, and null elsewhere.
  Future<String?> frameOf(FlutterView view) async => Platform.isMacOS
      ? await _drive.invokeMethod<String>('windowFrame', {'view': view.viewId})
      : null;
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
    final frame = await frameOf(view);
    check('$name: not full screen at first', !fullscreen.value, _shown(before));
    for (final display in [null, view.display]) {
      final how = display == null ? 'no display named' : 'its display named';
      face.heard.clear();
      fullscreen.request(true, display: display);
      await until(() => fullscreen.value && size().width >= screen.width - 1);
      await settled();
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
      await settled();
      check('$name, $how: back', !fullscreen.value);
      final now = await frameOf(view);
      check(
        '$name, $how: its size${frame == null ? '' : ' and place'} as before',
        size() == before && now == frame,
        '${_shown(size())}${now == null ? '' : ', $now'}',
      );
      check(
        '$name, $how: heard both',
        '${face.heard}' == '[true, false]',
        '${face.heard}',
      );
    }
    if (!system) continue;
    for (final (how, byCall, by) in [
      if (Platform.isMacOS) ...[
        ('by the menu', false, 'menu'),
        ('by the green button', false, 'button'),
        ('by the call and back by the menu', true, 'menu'),
        ('by the call and back by the green button', true, 'button'),
      ] else ...[
        ('by the system', false, ''),
        ('by the call and back by the system', true, ''),
      ],
    ]) {
      face.heard.clear();
      for (final on in [true, false]) {
        if (on && byCall) {
          fullscreen.request(true);
        } else if (Platform.isMacOS) {
          final answer = await _drive.invokeMethod<String>('toggleFullScreen', {
            'view': view.viewId,
            'by': by,
          });
          if (answer != 'done') check('$name, $how: $by', false, '$answer');
        } else {
          await File('$folder/asked.txt').writeAsString(
            'caney full screen check${name == 'main' ? '' : ' 2'}\n',
            mode: FileMode.append,
            flush: true,
          );
        }
        bool done() =>
            fullscreen.value == on &&
            (on ? size().width >= screen.width - 1 : size() == before);
        await until(done);
        await settled();
        final now = await frameOf(view);
        check(
          '$name, $how: ${on ? 'full screen' : 'back, its size${frame == null ? '' : ' and place'} as before'}',
          done() && (on || now == frame),
          '${fullscreen.value}, ${_shown(size())}${now == null ? '' : ', $now'}',
        );
      }
      check(
        '$name, $how: heard both',
        '${face.heard}' == '[true, false]',
        '${face.heard}',
      );
    }
  }
  if (Platform.isMacOS) {
    final moves = await _drive.invokeMapMethod<String, Object?>(
      'fullScreenMoves',
    );
    lines.add('NOTE each change took ${moves!['took']} ms');
  }
  await File('$folder/fullscreen.txt').writeAsString('${lines.join('\n')}\n');
  exit(failed ? 1 : 0);
}
