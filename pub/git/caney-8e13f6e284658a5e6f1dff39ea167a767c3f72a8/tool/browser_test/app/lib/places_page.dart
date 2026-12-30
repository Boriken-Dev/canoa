// The page `tool/browser_test/places.mjs` drives, with `?places` in its address: two buttons, each opening a window of a kind of its own,
// with the sizes kept in the page's `localStorage`. `window.probePlaces()` tells where the buttons are and how many windows are open.
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:caney/caney.dart';
import 'package:flutter/widgets.dart';
import 'package:web/web.dart' as web;

final placesMode = web.window.location.search.contains('places');

final pagePlaces = WindowPlaces(browserLayoutStore('caney-places'));

const _kinds = ['run', 'chat'];
final _buttons = {for (final kind in _kinds) kind: GlobalKey()};
AppWindows? _windows;

Widget placesPage() {
  globalContext['probePlaces'] = (() => jsonEncode({
    'open': _windows?.windows.length,
    for (final MapEntry(:key, :value) in _buttons.entries) key: _rect(value),
  }).toJS).toJS;
  return const _Page();
}

Map<String, double>? _rect(GlobalKey key) {
  final box = key.currentContext?.findRenderObject() as RenderBox?;
  if (box == null || !box.hasSize) return null;
  final at = box.localToGlobal(Offset.zero);
  return {'x': at.dx, 'y': at.dy, 'w': box.size.width, 'h': box.size.height};
}

class _Page extends StatelessWidget {
  const _Page();

  @override
  Widget build(BuildContext context) {
    final windows = _windows = AppWindows.of(context);
    return Directionality(
      textDirection: TextDirection.ltr,
      child: ColoredBox(
        color: const Color(0xFFFFFFFF),
        child: Align(
          alignment: Alignment.topLeft,
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              for (final kind in _kinds)
                GestureDetector(
                  key: _buttons[kind],
                  onTap: () => windows.open(
                    WindowRequest(
                      kind: kind,
                      title: 'caney places $kind',
                      size: const Size(480, 320),
                      builder: (_) =>
                          const ColoredBox(color: Color(0xFF204060)),
                    ),
                  ),
                  child: Container(
                    margin: const EdgeInsets.all(16),
                    padding: const EdgeInsets.all(12),
                    color: const Color(0xFFDDDDDD),
                    child: Text(
                      kind,
                      style: const TextStyle(color: Color(0xFF000000)),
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
