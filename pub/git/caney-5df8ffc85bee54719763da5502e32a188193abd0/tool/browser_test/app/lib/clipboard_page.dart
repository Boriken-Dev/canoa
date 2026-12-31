// The page `tool/browser_test/clipboard.mjs` drives, with `?clipboard` in its address: a box for each thing it does with the clipboard, in
// the page and in the window the "open" box opens. What came of it is read back through `window.probeClipboard()`.
import 'dart:async';
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:caney/caney.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:web/web.dart' as web;

final clipboardMode = web.window.location.search.contains('clipboard');

final _boxes = <int, Map<String, GlobalKey>>{};
final _heard = <String>[];
int _fetched = 0;

final _png = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==',
);

String _names(Iterable<ClipKind> kinds) =>
    kinds.isEmpty ? '-' : kinds.map((it) => it.name).join(',');

Widget clipboardPage() {
  clipboardWatch.addListener(() {
    _heard.add(switch (clipboardWatch.value) {
      final news? =>
        'news ${_names(news.kinds ?? const {})} private ${news.isPrivate}',
      null => 'news own',
    });
  });
  globalContext['probeClipboard'] = (() => jsonEncode({
    'watched': clipboardWatch.available,
    'heard': _heard,
    'fetched': _fetched,
    'views': {
      for (final MapEntry(key: view, value: boxes) in _boxes.entries)
        '$view': {
          for (final MapEntry(:key, :value) in boxes.entries) key: _rect(value),
        },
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

Future<Uint8List?> _later() async {
  _fetched++;
  await Future<void>.delayed(const Duration(milliseconds: 400));
  return _png;
}

final class _Face extends StatefulWidget {
  const _Face();

  @override
  State<_Face> createState() => _FaceState();
}

final class _FaceState extends State<_Face> {
  final _keys = <String, GlobalKey>{};
  int? _view;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _boxes[_view = View.of(context).viewId] = _keys;
  }

  @override
  void dispose() {
    _boxes.remove(_view);
    super.dispose();
  }

  Future<void> _read({int most = 1 << 20}) async {
    final answer = await readClipboard(context, maxBytes: most);
    _heard.add(switch (answer) {
      ClipboardRead(:final contents, :final tooLarge) =>
        'read text ${contents.text} html ${contents.html} picture ${contents.picture?.take(4).toList()} '
            'private ${contents.isPrivate} large ${_names(tooLarge)}',
      ClipboardRefused() => 'read refused',
      ClipboardIsPrivate() => 'read private',
      ClipboardUnanswered() => 'read unanswered',
    });
  }

  Future<void> _text() async {
    final answer = await clipboardText(context);
    _heard.add(switch (answer) {
      PastedText(:final text) => 'text $text',
      PasteRefused() => 'text, refused',
      PasteUnanswered() => 'text, unanswered',
    });
  }

  Future<void> _write(ClipboardOffer offer, {bool now = false}) async {
    final answer = await writeClipboard(context, offer, fetchNow: now);
    _heard.add(switch (answer) {
      ClipboardWritten(:final fetchedNow) => 'wrote ${_names(fetchedNow)}',
      ClipboardWriteRefused() => 'wrote refused',
      ClipboardWriteUnavailable(:final kinds, :final later) =>
        'wrote unavailable never ${_names(kinds)} later ${_names(later)}',
    });
  }

  Widget _box(String name, VoidCallback onTap) => GestureDetector(
    key: _keys.putIfAbsent(name, GlobalKey.new),
    behavior: HitTestBehavior.opaque,
    onTap: onTap,
    child: Container(
      width: 90,
      height: 50,
      margin: const EdgeInsets.all(4),
      color: const Color(0xFFDDDDDD),
      child: Text(name, style: const TextStyle(color: Color(0xFF000000))),
    ),
  );

  @override
  Widget build(BuildContext context) => Directionality(
    textDirection: TextDirection.ltr,
    child: ColoredBox(
      color: const Color(0xFFFFFFFF),
      child: Wrap(
        children: [
          _box('open', () {
            AppWindows.of(context).open(
              WindowRequest(
                kind: 'clipboard',
                title: 'clipboard',
                size: const Size(500, 300),
                builder: (_) => const _Face(),
              ),
            );
          }),
          _box('read', _read),
          _box('text', _text),
          _box('slow', () {
            unawaited(
              _write(
                ClipboardOffer(
                  text: ClipValue.later(() async {
                    await Future<void>.delayed(const Duration(seconds: 2));
                    return 'older';
                  }),
                ),
                now: true,
              ),
            );
            _heard.add('slow');
          }),
          _box('small', () => _read(most: 6)),
          _box(
            'write',
            () => _write(
              ClipboardOffer(
                text: const ClipValue('año'),
                html: const ClipValue('<b>ñ</b>'),
                picture: ClipValue(_png),
              ),
            ),
          ),
          _box(
            'later',
            () => _write(ClipboardOffer(picture: ClipValue.later(_later))),
          ),
          _box(
            'now',
            () => _write(
              ClipboardOffer(
                text: const ClipValue('beside'),
                picture: ClipValue.later(_later),
              ),
              now: true,
            ),
          ),
          _box(
            'some',
            () => _write(
              ClipboardOffer(
                text: const ClipValue('the text'),
                html: ClipValue.later(
                  () => Future.delayed(
                    const Duration(milliseconds: 300),
                    () => null,
                  ),
                ),
              ),
              now: true,
            ),
          ),
          _box(
            'nothing',
            () => _write(
              ClipboardOffer(text: ClipValue.later(() async => null)),
              now: true,
            ),
          ),
          _box(
            'files',
            () => _write(
              const ClipboardOffer(
                text: ClipValue('t'),
                files: ClipValue(['/a']),
              ),
            ),
          ),
        ],
      ),
    ),
  );
}
