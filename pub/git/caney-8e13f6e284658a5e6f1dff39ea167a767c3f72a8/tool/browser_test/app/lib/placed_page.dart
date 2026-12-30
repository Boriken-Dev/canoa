// The page `tool/browser_test/placed.mjs` drives, with `?placed` in its address: buttons that open a pop-up where the app says, move
// it, and open again the windows open as the page last went. `window.probePlaced()` tells where the buttons are, what is open and
// what is offered.
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:caney/caney.dart';
import 'package:flutter/widgets.dart';
import 'package:web/web.dart' as web;

final placedMode = web.window.location.search.contains('placed');

final pagePlaced = WindowPlaces(
  browserLayoutStore('caney-placed'),
  rememberOpen: true,
);

const _names = ['placed', 'move', 'far', 'one', 'two', 'again'];
final _buttons = {for (final name in _names) name: GlobalKey()};
AppWindows? _windows;
AppWindowHandle? _placed;
Object? _answer;

Widget placedPage() {
  globalContext['probePlaced'] = (() => jsonEncode({
    'open': [for (final window in _windows?.windows ?? []) window.title],
    'last': [for (final last in pagePlaced.lastOpen) last.title],
    'answer': _answer,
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

WindowRequest _request(String title, {WindowPlace? place}) => WindowRequest(
  kind: title,
  title: title,
  size: const Size(400, 300),
  place: place,
  builder: (_) => const ColoredBox(color: Color(0xFF204060)),
);

class _Page extends StatelessWidget {
  const _Page();

  void _tap(String name) {
    final windows = _windows!;
    switch (name) {
      case 'placed':
        _placed = windows.open(
          _request(name, place: const WindowPlace(Offset(100, 80))),
        );
      case 'move':
        _answer = _placed?.setPlace(const WindowPlace(Offset(300, 200)));
      case 'far':
        _answer = _placed?.setPlace(const WindowPlace(Offset(100000, 100000)));
      case 'again':
        _answer = [
          for (final refused in pagePlaced.openAgain(
            windows,
            (last) => _request(last.title),
          ))
            refused.title,
        ];
      default:
        windows.open(_request(name));
    }
  }

  @override
  Widget build(BuildContext context) {
    _windows = AppWindows.of(context);
    return Directionality(
      textDirection: TextDirection.ltr,
      child: ColoredBox(
        color: const Color(0xFFFFFFFF),
        child: Align(
          alignment: Alignment.topLeft,
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              for (final name in _names)
                GestureDetector(
                  key: _buttons[name],
                  onTap: () => _tap(name),
                  child: Container(
                    margin: const EdgeInsets.all(8),
                    padding: const EdgeInsets.all(12),
                    color: const Color(0xFFDDDDDD),
                    child: Text(
                      name,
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
