// The app's shortcut table bound over an empty page, for a browser test: each shortcut records its id when it fires. Only a release
// build shows a table that tells its chords apart by something debug builds alone have. Built beside the app with
//   flutter build web --release --no-web-resources-cdn -t tool/shortcuts_page.dart -o <dir>
// and driven by `clients/browser/chromium/e2e/shortcuts.mjs`.
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:canoa/chat/palette.dart';
import 'package:canoa/popout/platform.dart' as platform;
import 'package:material_ui/material_ui.dart';

final List<String> _fired = [];

void main() {
  final bindings = shortcutTable().bindings({
    for (final spec in appShortcuts)
      if (spec.keys != null) spec.id: () => _fired.add(spec.id),
  });
  globalContext.setProperty('shortcutsFired'.toJS, (() => jsonEncode(_fired).toJS).toJS);
  globalContext.setProperty('shortcutsBound'.toJS, (() => bindings.length.toJS).toJS);
  platform.startApp(
    MaterialApp(
      home: CallbackShortcuts(
        bindings: bindings,
        child: const Focus(autofocus: true, child: Scaffold(body: Center(child: Text('shortcuts')))),
      ),
    ),
  );
}
