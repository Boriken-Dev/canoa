// The page `tool/browser_test/playback.mjs` drives (the test app opened with `?playback`): a `<video>` the page makes, one `PictureHost`
// of it, and `PictureSurface`s in the page (one, or two), in a window `AppWindows` opens, and in a shell panel that goes out to a window
// of its own. Each surface has a Flutter button drawn over the picture and a gesture detector around it, which count their taps.
// The harness gives the video its source and reads everything back through `window.probePlayback`.
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:caney/caney.dart';
import 'package:material_ui/material_ui.dart';
import 'package:web/web.dart' as web;

import 'keep_awake_probe.dart';
import 'now_playing_probe.dart';

final playbackMode = Uri.base.queryParameters.containsKey('playback');

/// The inline style the page gives the video before the host takes it, which the host's dispose gives back.
const playbackStyle = 'outline: 3px solid rgb(1, 2, 3); opacity: 0.99;';

final _layout = ShellLayout();
late final web.HTMLVideoElement _video;
final _host = ValueNotifier<PictureHost?>(null);
final _page = ValueNotifier(true);
final _second = ValueNotifier(false);
final _takes = ValueNotifier(false);
final _resumes = <Map<String, Object?>>[];
final _taps = <String, int>{};
final _placeholders = <String, int>{};
final _overKeys = <String, GlobalKey>{};
final _areaKeys = <String, GlobalKey>{};
AppWindowHandle? _window;
BuildContext? _inApp;

PictureHost _makeHost() => PictureHost(
  ElementPicture(_video),
  resume: (restart) async {
    _resumes.add({
      'at': restart.at.inMicroseconds / 1e6,
      'playing': restart.playing,
      'readyState': _video.readyState,
      'currentTime': _video.currentTime,
    });
    _video.currentTime = restart.at.inMicroseconds / 1e6;
    if (restart.playing) await _video.play().toDart;
  },
);

/// The page's app: a frame whose main view holds the page's surfaces and whose right panel holds one more.
Widget playbackPage() {
  final home = web.document.createElement('div')..id = 'playback-home';
  web.document.body!.append(home);
  _video = web.document.createElement('video') as web.HTMLVideoElement
    ..setAttribute('style', playbackStyle)
    ..playsInline = true;
  home.append(_video);
  globalContext['playbackVideo'] = _video;
  _host.value = _makeHost();
  probeNowPlaying();
  probeKeepAwake();
  globalContext['probePlayback'] = JSObject()
    ..['state'] = (() => _state().toJS).toJS
    ..['set'] = ((JSString name, JSBoolean value) {
      final on = value.toDart;
      switch (name.toDart) {
        case 'page':
          _page.value = on;
        case 'second':
          _second.value = on;
        case 'takesPointer':
          _takes.value = on;
        case 'panel':
          _layout.setPanelOpen(PanelSlot.right, on);
      }
    }).toJS
    ..['open'] = (() => _open().toJS).toJS
    ..['close'] = (() {
      _window?.close();
      _window = null;
    }).toJS
    ..['disposeHost'] = (() {
      _host.value?.dispose();
      _host.value = null;
    }).toJS
    ..['newHost'] = (() {
      _host.value?.dispose();
      _host.value = _makeHost();
    }).toJS;
  return MaterialApp(
    debugShowCheckedModeBanner: false,
    theme: ThemeData(colorSchemeSeed: Colors.teal),
    home: ShellFrame(
      layout: _layout,
      breakpoints: const ShellBreakpoints(phone: 0, compact: 0, wide: 0),
      sections: [
        AppSection(
          id: 'watch',
          label: 'Watch',
          icon: Icons.movie_outlined,
          main: (context) {
            _inApp = context;
            return Padding(
              padding: const EdgeInsets.all(12),
              child: ListenableBuilder(
                listenable: Listenable.merge([_page, _second]),
                builder: (context, _) => Row(
                  children: [
                    if (_page.value)
                      const Expanded(child: _Block(name: 'page')),
                    if (_second.value) ...[
                      const SizedBox(width: 12),
                      const Expanded(child: _Block(name: 'second')),
                    ],
                  ],
                ),
              ),
            );
          },
        ),
      ],
      right: ShellPanel(
        title: 'Picture',
        windowTitle: 'caney picture panel',
        windowSize: const Size(560, 420),
        body: (_) => Padding(
          padding: const EdgeInsets.all(12),
          child: const _Block(name: 'panel'),
        ),
      ),
    ),
  );
}

String _open() {
  final context = _inApp;
  if (context == null) return 'no context';
  final handle = AppWindows.of(context).open(
    WindowRequest(
      kind: 'picture',
      title: 'caney picture window',
      size: const Size(640, 480),
      builder: (_) => Directionality(
        textDirection: TextDirection.ltr,
        child: ColoredBox(
          color: const Color(0xFFFFFFFF),
          child: Padding(
            padding: const EdgeInsets.all(12),
            child: const _Block(name: 'window'),
          ),
        ),
      ),
      onClosed: () => _window = null,
    ),
  );
  _window = handle;
  return handle == null ? 'refused' : 'window';
}

/// A surface with a button drawn over it and a gesture detector around it.
class _Block extends StatelessWidget {
  const _Block({required this.name});

  final String name;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([_host, _takes]),
    builder: (context, _) => GestureDetector(
      key: _areaKeys.putIfAbsent(name, GlobalKey.new),
      behavior: HitTestBehavior.opaque,
      onTap: () => _count('$name.around'),
      child: Stack(
        fit: StackFit.expand,
        children: [
          PictureSurface(
            host: _host.value,
            takesPointer: _takes.value,
            placeholder: _Placeholder(name: name),
          ),
          Align(
            alignment: Alignment.topLeft,
            child: GestureDetector(
              key: _overKeys.putIfAbsent(name, GlobalKey.new),
              onTap: () => _count('$name.over'),
              child: Container(
                width: 96,
                height: 40,
                color: const Color(0xFF204060),
                alignment: Alignment.center,
                child: const Text(
                  'over',
                  style: TextStyle(color: Color(0xFFFFFFFF), fontSize: 14),
                ),
              ),
            ),
          ),
        ],
      ),
    ),
  );
}

void _count(String what) => _taps[what] = (_taps[what] ?? 0) + 1;

/// What a surface shows while the picture is elsewhere: counted while it is in the tree, by surface.
class _Placeholder extends StatefulWidget {
  const _Placeholder({required this.name});

  final String name;

  @override
  State<_Placeholder> createState() => _PlaceholderState();
}

class _PlaceholderState extends State<_Placeholder> {
  @override
  void initState() {
    super.initState();
    _placeholders[widget.name] = (_placeholders[widget.name] ?? 0) + 1;
  }

  @override
  void dispose() {
    _placeholders[widget.name] = _placeholders[widget.name]! - 1;
    super.dispose();
  }

  @override
  Widget build(BuildContext context) =>
      const ColoredBox(color: Color(0xFF808080));
}

Map<String, Object?>? _rect(GlobalKey? key) {
  final element = key?.currentContext;
  final box = element?.findRenderObject();
  if (element == null || box is! RenderBox || !box.attached || !box.hasSize) {
    return null;
  }
  final at = box.localToGlobal(Offset.zero);
  return {
    'view': View.of(element).viewId,
    'x': at.dx,
    'y': at.dy,
    'w': box.size.width,
    'h': box.size.height,
  };
}

String _state() => jsonEncode({
  'move': _host.value?.move.value.name,
  'resumes': _resumes,
  'taps': _taps,
  'placeholders': _placeholders,
  'window': _window != null,
  'mainView': globalContext['caneyMainView'].dartify(),
  'blocks': {
    for (final name in _areaKeys.keys)
      name: {'area': _rect(_areaKeys[name]), 'over': _rect(_overKeys[name])},
  },
  'words': {
    'menu': const ShellWords().panelMenu,
    'out': const ShellWords().panelWindow,
    'back': const ShellWords().panelBack,
  },
  'buttons': [
    if (WidgetsBinding.instance.rootElement case final root?) ..._buttons(root),
  ],
});

List<Map<String, Object?>> _buttons(Element root) {
  final found = <Map<String, Object?>>[];
  void visit(Element element) {
    final widget = element.widget;
    // An entry of an open menu by its words.
    final said = switch (widget) {
      IconButton(:final tooltip) => tooltip,
      Text(:final data) => data,
      _ => null,
    };
    if (said != null) {
      final box = element.findRenderObject();
      if (box is RenderBox && box.attached && box.hasSize) {
        final at = box.localToGlobal(Offset.zero);
        found.add({
          'tooltip': said,
          'view': View.of(element).viewId,
          'rect': {
            'x': at.dx,
            'y': at.dy,
            'w': box.size.width,
            'h': box.size.height,
          },
        });
      }
    }
    element.visitChildren(visit);
  }

  root.visitChildren(visit);
  return found;
}
