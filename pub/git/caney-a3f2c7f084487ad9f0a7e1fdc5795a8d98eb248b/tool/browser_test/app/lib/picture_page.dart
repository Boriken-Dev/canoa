// The page `tool/browser_test/picture.mjs` drives (the test app opened with `?picture&other=<origin>`): pictures of another
// server, with and without leave to read them, in the page and in a window `AppWindows` opens. `AppPicture` and Flutter's
// own `<img>` fallback stand side by side, and what each did is read back through `window.probePicture`. It can also put
// in the page, and take away, a picture that never finishes and a GIF that hides its size.
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:caney/caney.dart';
import 'package:material_ui/material_ui.dart';

final pictureMode = Uri.base.queryParameters.containsKey('picture');
final _other = Uri.base.queryParameters['other'] ?? '';

final _failures = <String, String>{};
final _taps = <String, int>{};
final _keys = <String, GlobalKey>{};
final _added = ValueNotifier<String?>(null);
BuildContext? _inApp;
AppWindowHandle? _window;

/// `?theirs` adds Flutter's own fallback beside caney's.
final _theirs = Uri.base.queryParameters.containsKey('theirs');

Widget picturePage() {
  globalContext['probePicture'] = JSObject()
    ..['state'] = (() => _state().toJS).toJS
    ..['open'] = (() => _open().toJS).toJS
    ..['add'] = ((JSString name) {
      _added.value = name.toDart;
    }).toJS
    ..['remove'] = (() {
      _added.value = null;
    }).toJS
    ..['close'] = (() {
      _window?.close();
      _window = null;
    }).toJS;
  return MaterialApp(
    debugShowCheckedModeBanner: false,
    home: Builder(
      builder: (context) {
        _inApp = context;
        return ColoredBox(
          color: Colors.white,
          child: Column(
            children: [
              const _Pictures('page'),
              ValueListenableBuilder(
                valueListenable: _added,
                builder: (_, name, _) =>
                    name == null ? const SizedBox() : _one(name),
              ),
            ],
          ),
        );
      },
    ),
  );
}

String _state() => jsonEncode({
  'failures': _failures,
  'taps': _taps,
  'window': _window != null,
  'places': {
    for (final MapEntry(:key, :value) in _keys.entries)
      if (value.currentContext?.findRenderObject() case final RenderBox box
          when box.attached)
        key: {
          'x': box.localToGlobal(Offset.zero).dx,
          'y': box.localToGlobal(Offset.zero).dy,
          'w': box.size.width,
          'h': box.size.height,
        },
  },
});

String _open() {
  final context = _inApp;
  if (context == null) return 'no context';
  _window = AppWindows.of(context).open(
    WindowRequest(
      kind: 'picture',
      title: 'caney picture window',
      size: const Size(520, 420),
      builder: (_) => const Directionality(
        textDirection: TextDirection.ltr,
        child: ColoredBox(color: Colors.white, child: _Pictures('window')),
      ),
    ),
  );
  return _window == null ? 'refused' : 'window';
}

/// `slow` never finishes, `timed` is given three seconds for it, `gif` says it is 1x1 and holds a larger frame.
Widget _one(String name) => SizedBox(
  width: 80,
  height: 40,
  child: AppPicture.address(
    name == 'gif' ? '$_other/hiding.gif' : '$_other/$name.png',
    key: ValueKey(name),
    limits: switch (name) {
      'timed' => const PictureLimits(maxFetchTime: Duration(seconds: 3)),
      'gif' => const PictureLimits(maxWidth: 100, maxHeight: 100),
      _ => const PictureLimits(),
    },
    failed: (_, failure) {
      _failures['page $name'] = '$failure';
      return const SizedBox.expand();
    },
  ),
);

class _Pictures extends StatelessWidget {
  const _Pictures(this.where);

  final String where;

  Widget _place(String name, Widget picture) {
    final at = '$where $name';
    return Padding(
      padding: const EdgeInsets.all(8),
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: () => _taps[at] = (_taps[at] ?? 0) + 1,
        child: SizedBox(
          key: _keys[at] ??= GlobalKey(),
          width: 160,
          height: 80,
          child: picture,
        ),
      ),
    );
  }

  Widget _ours(String name, String address, PictureWebMode mode) => _place(
    name,
    AppPicture.address(
      address,
      webMode: mode,
      failed: (_, failure) {
        _failures['$where $name'] = '$failure';
        return const SizedBox.expand();
      },
    ),
  );

  @override
  Widget build(BuildContext context) => Wrap(
    children: [
      _ours('readable', '$_other/leave.png', PictureWebMode.decodeOnly),
      _ours('blocked', '$_other/a.png', PictureWebMode.decodeOnly),
      _ours('element', '$_other/a.png?element', PictureWebMode.elementFallback),
      _ours('huge', '$_other/huge.png?element', PictureWebMode.elementFallback),
      if (_theirs)
        _place(
          'flutter',
          Image.network(
            '$_other/a.png?flutter',
            fit: BoxFit.contain,
            webHtmlElementStrategy: WebHtmlElementStrategy.fallback,
          ),
        ),
    ],
  );
}
