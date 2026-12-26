// The page `tool/browser_test/input.mjs` drives, with `?input` in its address: a place for the system's keys, one for the pointer's
// lock and one for a picture as the pointer, in the page and in the window the "open" button opens. What each view heard is read
// back through `window.probeInput()`; `window.inputPicture(name)` gives another picture, `window.inputFocus(view)` takes the focus out of
// the places of the view.
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:caney/caney.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:web/web.dart' as web;

final inputMode = web.window.location.search.contains('input');

final _faces = <int, _FaceState>{};
final _keys = <String>[];

PointerPicture _square(int side, List<int> colour, {double scale = 1}) =>
    PointerPicture(
      Uint8List.fromList([for (var at = 0; at < side * side; at++) ...colour]),
      width: side,
      height: side,
      scale: scale,
      hotSpot: const Offset(4, 6),
    );

final _pictures = {
  'red': _square(24, [255, 0, 0, 255]),
  'dense': _square(48, [0, 0, 255, 128], scale: 2),
  'large': _square(300, [0, 160, 0, 255]),
};
final _picture = ValueNotifier<PointerPicture?>(_pictures['red']);

Widget inputPage() {
  systemKeys.addListener(() => _keys.add(systemKeys.value.name));
  globalContext['probeInput'] = (() => jsonEncode({
    'keys': systemKeys.value.name,
    'said': _keys,
    'views': {
      for (final MapEntry(:key, :value) in _faces.entries)
        '$key': {
          'available': value.lock?.available,
          'locked': value.lock?.value,
          'heard': value.heard,
          'motions': value.motions,
          'boxes': {
            for (final MapEntry(:key, :value) in value.boxes.entries)
              key: _rect(value),
          },
        },
    },
  }).toJS).toJS;
  globalContext['inputPicture'] = ((String name) {
    _picture.value = _pictures[name];
  }).toJS;
  globalContext['inputFocus'] = ((int view) {
    _faces[view]!.outside.requestFocus();
  }).toJS;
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
  final boxes = {
    for (final name in ['keys', 'full', 'lock', 'picture', 'plain', 'open'])
      name: GlobalKey(),
  };
  final inside = FocusNode();
  final onLock = FocusNode();
  final outside = FocusNode();
  final heard = <String>[];
  final motions = <List<double>>[];
  PointerLock? lock;
  int? _view;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _faces[_view = View.of(context).viewId] = this;
  }

  @override
  void dispose() {
    _faces.remove(_view);
    inside.dispose();
    onLock.dispose();
    outside.dispose();
    super.dispose();
  }

  Widget _box(String name, VoidCallback onTap) => GestureDetector(
    key: boxes[name],
    behavior: HitTestBehavior.opaque,
    onTap: onTap,
    child: Container(
      width: 90,
      height: 60,
      color: const Color(0xFFDDDDDD),
      margin: const EdgeInsets.all(4),
      child: Text(name, style: const TextStyle(color: Color(0xFF000000))),
    ),
  );

  @override
  Widget build(BuildContext context) => Directionality(
    textDirection: TextDirection.ltr,
    child: ColoredBox(
      color: const Color(0xFFFFFFFF),
      child: Align(
        alignment: Alignment.topLeft,
        child: Wrap(
          children: [
            SystemKeysArea(
              child: Focus(
                focusNode: inside,
                onKeyEvent: (_, event) {
                  heard.add(
                    '${event is KeyUpEvent ? 'up' : 'down'} ${event.logicalKey.keyLabel}',
                  );
                  return KeyEventResult.handled;
                },
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    _box('keys', inside.requestFocus),
                    _box('full', () {
                      final full = WindowFullscreen.of(this.context)!;
                      full.request(!full.value);
                    }),
                    PointerLockArea(
                      onMotion: (by) => motions.add([by.dx, by.dy]),
                      child: Builder(
                        builder: (context) {
                          lock = PointerLock.of(context);
                          return Focus(
                            focusNode: onLock,
                            child: _box('lock', () {
                              onLock.requestFocus();
                              lock!.request();
                            }),
                          );
                        },
                      ),
                    ),
                  ],
                ),
              ),
            ),
            ValueListenableBuilder(
              valueListenable: _picture,
              builder: (context, picture, child) =>
                  PointerPictureArea(picture: picture, child: child!),
              child: _box('picture', () {}),
            ),
            Focus(
              focusNode: outside,
              child: _box('plain', outside.requestFocus),
            ),
            _box(
              'open',
              () => AppWindows.of(context).open(
                WindowRequest(
                  kind: 'input',
                  title: 'caney input window',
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
