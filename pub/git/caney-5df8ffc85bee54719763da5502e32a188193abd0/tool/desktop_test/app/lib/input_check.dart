// With CANEY_DESKTOP_INPUT set: two windows, each with a place for the system's keys, one for the pointer's lock, one for a picture
// as the pointer and one that asks for nothing. It is driven from outside, by a compositor's pointer and keyboard (`check_linux.sh
// --only input` and `--only tiled`) or by a person (`remote_keys.ps1`), and says what it saw in the folder CANEY_DESKTOP_CHECK names:
//
// - `views.json`: the windows, and the boxes `keys`, `lock`, `picture` and `plain` of each, in the view's logical pixels;
// - `heard.txt`: `keys held` (each value of `systemKeys`), `view 1 down Tab`, `view 1 locked true`, `view 1 motion 3.0 -2.0`,
//   `view 1 hover 12.0 40.0`, `view 1 pressed plain`;
// - `commands.txt`, a command a line: `picture red|blue|large|none`,
//   `hang SECONDS` (this isolate does nothing else meanwhile), `close` (the second window), `report`, `quit`.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:caney/caney.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

const _boxes = ['keys', 'lock', 'picture', 'plain'];
const _colours = [0xFFB0C8E0, 0xFFC8E0B0, 0xFFE0E0E0, 0xFFFFFFFF];
const _words = [
  "Click here: the system's keys go to the app",
  'Click here: the pointer is locked too',
  'Move here: the pointer is a picture',
  'Click here: nothing is held',
];

late final Directory _folder;
final _faces = <int, _FaceState>{};
AppWindowHandle? _second;
int? _mainView;
var _commandsRead = 0;

// The pointer is hot at its left upper corner: a square of one colour, 2 pixels to a logical one.
PointerPicture _square(int side, List<int> colour) => PointerPicture(
  Uint8List.fromList([for (var at = 0; at < side * side; at++) ...colour]),
  width: side,
  height: side,
  scale: 2,
);

final _pictures = {
  'red': _square(40, [255, 0, 0, 255]),
  'blue': _square(40, [0, 0, 255, 255]),
  'large': _square(400, [0, 160, 0, 255]),
};
final _picture = ValueNotifier<PointerPicture?>(_pictures['red']);

void _write(String line) =>
    File('${_folder.path}/heard.txt')
        .writeAsStringSync('$line\n', mode: FileMode.append);

/// The app of this check, in place of the panels.
Widget inputApp() => WidgetsApp(
  color: const Color(0xFF204060),
  debugShowCheckedModeBanner: false,
  pageRouteBuilder: <T>(settings, builder) => PageRouteBuilder<T>(
    settings: settings,
    pageBuilder: (context, _, _) => builder(context),
  ),
  home: const _Face(),
);

final class _Face extends StatefulWidget {
  const _Face();

  @override
  State<_Face> createState() => _FaceState();
}

final class _FaceState extends State<_Face> {
  final keys = [for (final box in _boxes) GlobalKey(debugLabel: box)];
  final nodes = [for (final box in _boxes) FocusNode(debugLabel: box)];
  int? view;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    view = View.of(context).viewId;
    _faces[view!] = this;
  }

  @override
  void dispose() {
    _faces.remove(view);
    for (final node in nodes) {
      node.dispose();
    }
    super.dispose();
  }

  AppWindowHandle? open() => AppWindows.of(context).open(
    WindowRequest(
      kind: 'input',
      title: 'caney files',
      size: const Size(640, 560),
      builder: (_) => const Directionality(
        textDirection: TextDirection.ltr,
        child: _Face(),
      ),
    ),
  );

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    final what = switch (event) {
      KeyDownEvent() => 'down',
      KeyUpEvent() => 'up',
      _ => 'repeat',
    };
    _write('view $view $what ${event.logicalKey.keyLabel}');
    return KeyEventResult.handled;
  }

  Widget _box(int at, {VoidCallback? onTap}) => Expanded(
    child: Focus(
      focusNode: nodes[at],
      onKeyEvent: _key,
      child: GestureDetector(
        key: keys[at],
        behavior: HitTestBehavior.opaque,
        onTapDown: (_) {
          _write('view $view pressed ${_boxes[at]}');
          nodes[at].requestFocus();
        },
        onTap: onTap,
        child: ColoredBox(
          color: Color(_colours[at]),
          child: Center(
            child: Text(
              _words[at],
              style: const TextStyle(fontSize: 16, color: Color(0xFF000000)),
            ),
          ),
        ),
      ),
    ),
  );

  @override
  Widget build(BuildContext context) => MouseRegion(
    onHover: (event) =>
        _write('view $view hover ${event.position.dx} ${event.position.dy}'),
    child: Column(
      children: [
        Expanded(
          child: SystemKeysArea(
            child: Row(
              children: [
                _box(0),
                Expanded(
                  child: PointerLockArea(
                    onMotion: (by) =>
                        _write('view $view motion ${by.dx} ${by.dy}'),
                    child: Builder(
                      builder: (context) {
                        final lock = PointerLock.of(context);
                        lock.removeListener(_locked);
                        lock.addListener(_locked);
                        _lock = lock;
                        return Row(children: [_box(1, onTap: lock.request)]);
                      },
                    ),
                  ),
                ),
              ],
            ),
          ),
        ),
        Expanded(
          child: Row(
            children: [
              Expanded(
                child: ValueListenableBuilder(
                  valueListenable: _picture,
                  builder: (context, picture, child) =>
                      PointerPictureArea(picture: picture, child: child!),
                  child: Row(children: [_box(2)]),
                ),
              ),
              _box(3),
            ],
          ),
        ),
      ],
    ),
  );

  PointerLock? _lock;
  void _locked() => _write('view $view locked ${_lock!.value}');
}

void _report() {
  final views = [
    for (final MapEntry(key: view, value: face) in _faces.entries)
      {
        'view': view,
        'title': view == _mainView ? 'caney_desktop_test' : 'caney files',
        'ratio': WidgetsBinding.instance.platformDispatcher
            .view(id: view)
            ?.devicePixelRatio,
        for (final (at, name) in _boxes.indexed)
          name: () {
            final box =
                face.keys[at].currentContext!.findRenderObject()! as RenderBox;
            final corner = box.localToGlobal(Offset.zero);
            return {
              'left': corner.dx,
              'top': corner.dy,
              'width': box.size.width,
              'height': box.size.height,
            };
          }(),
      },
  ];
  File('${_folder.path}/views.json.part')
    ..writeAsStringSync(jsonEncode(views))
    ..renameSync('${_folder.path}/views.json');
}

void _command(String line) {
  final words = line.split(' ');
  switch (words.first) {
    case 'picture':
      _picture.value = _pictures[words[1]];
      _write('picture ${words[1]}');
    case 'hang':
      _write('hangs');
      final watch = Stopwatch()..start();
      while (watch.elapsed.inSeconds < int.parse(words[1])) {}
      _write('hung');
    case 'close':
      _second?.close();
      _second = null;
      _write('closed');
    case 'report':
      WidgetsBinding.instance.addPostFrameCallback((_) {
        _report();
        _write('reported');
      });
      WidgetsBinding.instance.scheduleFrame();
    case 'quit':
      unawaited(SystemNavigator.pop());
  }
}

/// Starts the servant of whoever drives this check in [folder].
Future<void> runInputCheck(String folder) async {
  _folder = Directory(folder);
  File('$folder/heard.txt').writeAsStringSync('');
  final commands = File('$folder/commands.txt');
  // After a hot restart the commands already there are the earlier start's.
  _commandsRead = commands.existsSync() ? commands.readAsLinesSync().length : 0;
  systemKeys.addListener(() => _write('keys ${systemKeys.value.name}'));
  _write('keys ${systemKeys.value.name}');
  while (_faces.isEmpty) {
    await Future<void>.delayed(const Duration(milliseconds: 50));
  }
  _mainView = _faces.keys.first;
  Timer.periodic(const Duration(milliseconds: 50), (_) {
    if (!commands.existsSync()) return;
    final lines = commands.readAsLinesSync();
    while (_commandsRead < lines.length) {
      _command(lines[_commandsRead++]);
    }
  });
  if (Platform.environment['CANEY_DESKTOP_WINDOWS'] != 'one') {
    _second = _faces.values.first.open();
    while (_faces.length < 2) {
      await Future<void>.delayed(const Duration(milliseconds: 50));
    }
  }
  await Future<void>.delayed(const Duration(milliseconds: 500));
  _command('report');
}
