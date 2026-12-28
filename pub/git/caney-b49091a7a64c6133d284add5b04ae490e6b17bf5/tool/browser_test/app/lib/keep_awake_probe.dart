// What `tool/browser_test/keep_awake.mjs` asks of the playback page (`?playback`): `KeepAwake` held and released, and whether each
// hold is active, through `window.probeKeepAwake`.
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:caney/caney.dart';

final _holds = <KeepAwake>[];

/// Puts `window.probeKeepAwake` in the page.
void probeKeepAwake() {
  globalContext['probeKeepAwake'] = JSObject()
    ..['available'] = (() => KeepAwake.available.toJS).toJS
    // The number of the new hold.
    ..['hold'] = (() {
      _holds.add(KeepAwake.hold(why: 'caney browser test'));
      return (_holds.length - 1).toJS;
    }).toJS
    ..['release'] = ((JSNumber hold) => _holds[hold.toDartInt].release()).toJS
    ..['active'] = ((
      JSNumber hold,
    ) => _holds[hold.toDartInt].active.value.toJS).toJS;
}
