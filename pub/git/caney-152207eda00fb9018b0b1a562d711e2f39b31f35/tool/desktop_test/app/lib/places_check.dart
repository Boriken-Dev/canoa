// Two windows whose size and place are remembered: `CANEY_DESKTOP_PLACES` names a folder, `places.json` there is the store and
// `views.json` says how large each window is drawn. Driven from outside, by `check_linux.sh --only places` and `places.ps1`: a script moves
// and sizes the windows, closes the main one, which ends the app, and starts it again. On macOS the app does it to itself, through the
// runner (`check_macos.sh --only places`): `CANEY_DESKTOP_PLACES_STEP` says what one start does (`leave`, `size`, `zoom`), and `told.txt`
// gets how the windows were before and after it.
import 'dart:convert';
import 'dart:io';

import 'package:caney/caney.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

const _main = 'caney places main', _side = 'caney places side';

const _drive = MethodChannel('caney_check/drive');

final _sizes = <String, Size>{};
final _views = <String, int>{};
late String _folder;

void runPlacesCheck(String folder) {
  _folder = folder;
  WindowsHost.run(
    const _Main(),
    mainWindow: const MainWindow(size: Size(700, 500), title: _main),
    places: WindowPlaces(
      fileLayoutStore('$folder/places.json'),
      onError: (error, _) => stderr.writeln('places: $error'),
    ),
  );
  if (Platform.environment['CANEY_DESKTOP_PLACES_STEP'] case final step?) {
    _takeStep(step);
  }
}

Future<void> _takeStep(String step) async {
  // Zooming is animated: the same sizes twice, 700 ms apart, are the end of it.
  Future<void> settled() async {
    var last = '';
    for (var i = 0; i < 40; i++) {
      await Future<void>.delayed(const Duration(milliseconds: 700));
      final now = '$_sizes';
      if (_views.length == 2 && now == last) return;
      last = now;
    }
  }

  Future<String> told() async => [
    for (final title in [_main, _side])
      '${_sizes[title]!.width} ${_sizes[title]!.height} '
          '${await _drive.invokeMethod<bool>('windowZoomed', {'view': _views[title]})}',
  ].join(' / ');

  await settled();
  final before = await told();
  if (step == 'size') {
    for (final (title, width, height) in [
      (_main, 900.0, 640.0),
      (_side, 510.0, 390.0),
    ]) {
      await _drive.invokeMethod<void>('resizeWindow', {
        'view': _views[title],
        'width': width,
        'height': height,
      });
    }
  } else if (step == 'zoom') {
    await _drive.invokeMethod<void>('zoomWindow', {'view': _views[_main]});
  }
  await settled();
  File('$_folder/told.txt').writeAsStringSync('$before\n${await told()}\n');
  await _drive.invokeMethod<void>('close', {'view': _views[_main]});
}

final class _Main extends StatefulWidget {
  const _Main();

  @override
  State<_Main> createState() => _MainState();
}

final class _MainState extends State<_Main> {
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      AppWindows.of(context).open(
        WindowRequest(
          kind: 'side',
          title: _side,
          size: const Size(420, 320),
          builder: (_) => const _Told(_side),
        ),
      );
    });
  }

  @override
  Widget build(BuildContext context) => const _Told(_main);
}

final class _Told extends StatelessWidget {
  const _Told(this.title);

  final String title;

  @override
  Widget build(BuildContext context) {
    final view = View.of(context);
    MediaQuery.maybeSizeOf(context);
    return LayoutBuilder(
      builder: (context, box) {
        _sizes[title] = box.biggest;
        _views[title] = view.viewId;
        final part = File('$_folder/views.part')
          ..writeAsStringSync(
            jsonEncode({
              for (final MapEntry(:key, :value) in _sizes.entries)
                key: [value.width, value.height, view.devicePixelRatio],
            }),
          );
        part.renameSync('$_folder/views.json');
        return const ColoredBox(color: Color(0xFF204060));
      },
    );
  }
}
