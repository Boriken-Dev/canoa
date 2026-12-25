// The page `tool/browser_test/fullscreen.mjs` drives, with `?fullscreen` in its address: a button that turns the full screen of the
// window it is drawn in on or off, and one that opens a window with the same two. What each view's `WindowFullscreen` says is read
// back through `window.probeFullscreen()`: its value, and the values its listeners heard.
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:caney/caney.dart';
import 'package:flutter/widgets.dart';
import 'package:web/web.dart' as web;

final fullscreenMode = web.window.location.search.contains('fullscreen');

final _views = <int, _FaceState>{};

Widget fullscreenPage() {
  globalContext['probeFullscreen'] = (() => jsonEncode({
    for (final MapEntry(:key, :value) in _views.entries)
      '$key': {
        'value': value._fullscreen?.value,
        'heard': value._heard,
        'buttons': {'full': _rect(value._full), 'open': _rect(value._open)},
      },
  }).toJS).toJS;
  return const _Face();
}

Map<String, double>? _rect(GlobalKey key) {
  final box = key.currentContext?.findRenderObject() as RenderBox?;
  if (box == null || !box.hasSize) return null;
  final at = box.localToGlobal(Offset.zero);
  return {'x': at.dx, 'y': at.dy, 'w': box.size.width, 'h': box.size.height};
}

class _Face extends StatefulWidget {
  const _Face();

  @override
  State<_Face> createState() => _FaceState();
}

class _FaceState extends State<_Face> {
  final _full = GlobalKey();
  final _open = GlobalKey();
  final _heard = <bool>[];
  WindowFullscreen? _fullscreen;
  late final int _view;

  void _hear() => _heard.add(_fullscreen!.value);

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_fullscreen != null) return;
    _views[_view = View.of(context).viewId] = this;
    _fullscreen = WindowFullscreen.of(context)?..addListener(_hear);
  }

  @override
  void dispose() {
    _fullscreen?.removeListener(_hear);
    _views.remove(_view);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    Widget button(GlobalKey key, String text, VoidCallback onTap) =>
        GestureDetector(
          key: key,
          onTap: onTap,
          child: Container(
            margin: const EdgeInsets.all(16),
            padding: const EdgeInsets.all(12),
            color: const Color(0xFFDDDDDD),
            child: Text(text, style: const TextStyle(color: Color(0xFF000000))),
          ),
        );
    return Directionality(
      textDirection: TextDirection.ltr,
      child: ColoredBox(
        color: const Color(0xFFFFFFFF),
        child: Align(
          alignment: Alignment.topLeft,
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              button(_full, 'full screen', () {
                final fullscreen = _fullscreen!;
                fullscreen.request(!fullscreen.value);
              }),
              button(
                _open,
                'open',
                () => AppWindows.of(context).open(
                  WindowRequest(
                    kind: 'fullscreen',
                    title: 'caney full screen window',
                    size: const Size(480, 320),
                    builder: (_) => const _Face(),
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
