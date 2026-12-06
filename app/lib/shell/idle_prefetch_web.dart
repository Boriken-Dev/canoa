import 'dart:async';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:web/web.dart' as web;

/// Whether the browser says the person asked to save data (`navigator.connection.saveData`, where the browser has it).
bool savingData() {
  try {
    final connection = (web.window.navigator as JSObject).getProperty<JSObject?>('connection'.toJS);
    if (connection == null) return false;
    return connection.getProperty<JSBoolean?>('saveData'.toJS)?.toDart ?? false;
  } on Object {
    return false;
  }
}

/// Completes when the browser has nothing better to do (`requestIdleCallback`, given up on after two seconds so a busy page still
/// loads), or after a short wait where the browser has no such callback.
Future<void> untilIdle() {
  final done = Completer<void>();
  void finish() {
    if (!done.isCompleted) done.complete();
  }

  final window = web.window as JSObject;
  if (window.has('requestIdleCallback')) {
    final options = JSObject()..['timeout'] = 2000.toJS;
    window.callMethod<JSAny?>('requestIdleCallback'.toJS, ((JSAny? _) => finish()).toJS, options);
  } else {
    Timer(const Duration(milliseconds: 500), finish);
  }
  return done.future;
}
