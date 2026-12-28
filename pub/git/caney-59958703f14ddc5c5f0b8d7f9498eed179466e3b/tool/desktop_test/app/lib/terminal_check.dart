// With CANEY_DESKTOP_TERMINAL set: two windows, each with a terminal whose program only notes what it is sent. A widget test takes keys the
// engine never gave, so what is typed here goes through the engine's own text input. It is driven from outside, by a compositor's
// keyboard (`check_linux.sh --only terminal`) or by a person (`terminal_keys.ps1`), and says what it saw in the folder
// CANEY_DESKTOP_CHECK names:
//
// - `views.json`: the windows, and the box `terminal` of each, in the view's logical pixels;
// - `heard.txt`: `view 1 typed "ls\r"` (JSON, all since the last `fresh`), `view 1 focused true`, `view 1 selected "text"`;
// - `commands.txt`, a command a line: `print VIEW JSON`, `select VIEW` (all of it), `fresh`, `report`, `quit`; after `fresh JSON` only
//   that text or its beginning is written down, anything else a person types or pastes is `typed something else`.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:caney/caney.dart';
import 'package:caney/terminal.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

late final Directory _folder;
final _faces = <int, _FaceState>{};
int? _mainView;
var _commandsRead = 0;
String? _want;

void _write(String line) =>
    File('${_folder.path}/heard.txt')
        .writeAsStringSync('$line\n', mode: FileMode.append, flush: true);

/// The app of this check, in place of the panels.
Widget terminalApp() => WidgetsApp(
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
  late final TerminalScreen screen = TerminalScreen(
    windowsHost: Platform.isWindows,
    onInput: (bytes) {
      typed += utf8.decode(bytes);
      _write(
        _want?.startsWith(typed) ?? true
            ? 'view $view typed ${jsonEncode(typed)}'
            : 'view $view typed something else',
      );
      // As a shell shows what is typed.
      screen.add(utf8.encode(utf8.decode(bytes).replaceAll('\r', '\r\n')));
    },
  );
  final node = FocusNode(debugLabel: 'terminal');
  final box = GlobalKey();
  String typed = '';
  int? view;

  @override
  void initState() {
    super.initState();
    node.addListener(() => _write('view $view focused ${node.hasFocus}'));
    screen.addListener(() {
      if (screen.selection case final text? when _want == null) {
        _write('view $view selected ${jsonEncode(text)}');
      }
    });
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    view = View.of(context).viewId;
    _faces[view!] = this;
    screen.add(utf8.encode('This is view $view. Click here and type.\r\n'));
  }

  @override
  void dispose() {
    _faces.remove(view);
    node.dispose();
    screen.dispose();
    super.dispose();
  }

  AppWindowHandle? open() => AppWindows.of(context).open(
    WindowRequest(
      kind: 'terminal',
      title: 'caney files',
      size: const Size(640, 560),
      builder: (_) => terminalApp(),
    ),
  );

  @override
  Widget build(BuildContext context) =>
      TerminalScreenView(screen, key: box, focusNode: node);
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
        'terminal': () {
          final box = face.box.currentContext!.findRenderObject()! as RenderBox;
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
  _FaceState face() => _faces[int.parse(words[1])]!;
  switch (words.first) {
    case 'print':
      face().screen.add(
        utf8.encode(jsonDecode(words.skip(2).join(' ')) as String),
      );
      _write('printed');
    case 'select':
      face().screen.selectAll();
    case 'fresh':
      _want = words.length < 2
          ? null
          : jsonDecode(words.skip(1).join(' ')) as String;
      for (final face in _faces.values) {
        face.typed = '';
      }
      _write('fresh');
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
Future<void> runTerminalCheck(String folder) async {
  _folder = Directory(folder);
  File('$folder/heard.txt').writeAsStringSync('');
  final commands = File('$folder/commands.txt');
  while (_faces.isEmpty) {
    await Future<void>.delayed(const Duration(milliseconds: 50));
  }
  _mainView = _faces.keys.first;
  _faces.values.first.open();
  while (_faces.length < 2) {
    await Future<void>.delayed(const Duration(milliseconds: 50));
  }
  await Future<void>.delayed(const Duration(milliseconds: 500));
  Timer.periodic(const Duration(milliseconds: 50), (_) {
    if (!commands.existsSync()) return;
    final lines = commands.readAsLinesSync();
    while (_commandsRead < lines.length) {
      _command(lines[_commandsRead++]);
    }
  });
  _command('report');
}
