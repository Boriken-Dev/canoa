// The page `tool/browser_test/close_guard.mjs` drives (the test app opened with `?guard`): a guard on the page, and one in each window a
// click opens. `window.holdGuard(page, windows)` says which have something to lose; `window.closeWindows()` is the app's own close.
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:caney/caney.dart';
import 'package:flutter/widgets.dart';

final guardMode = Uri.base.queryParameters.containsKey('guard');

var _page = false;
var _windows = false;
var _asked = 0;
var _open = <AppWindowHandle>[];

Future<bool> _ask(BuildContext context) async {
  _asked++;
  return true;
}

Widget guardPage() {
  globalContext['probeGuard'] = (() => jsonEncode({
    'open': _open.where((each) => !each.isClosed).length,
    'asked': _asked,
  }).toJS).toJS;
  globalContext['holdGuard'] = ((bool page, bool windows) {
    _page = page;
    _windows = windows;
  }).toJS;
  globalContext['closeWindows'] = (() {
    for (final window in _open) {
      window.close();
    }
  }).toJS;
  return Directionality(
    textDirection: TextDirection.ltr,
    child: CloseGuard(
      holds: () => _page,
      ask: _ask,
      child: Builder(
        builder: (context) => GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: () {
            final window = AppWindows.of(context).open(
              WindowRequest(
                kind: 'guarded',
                title: 'Guarded',
                size: const Size(300, 200),
                builder: (_) => CloseGuard(
                  holds: () => _windows,
                  ask: _ask,
                  child: const SizedBox.expand(),
                ),
              ),
            );
            if (window != null) _open = [..._open, window];
          },
          child: const Text('Open a window'),
        ),
      ),
    ),
  );
}
