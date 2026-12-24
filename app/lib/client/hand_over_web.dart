import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:caney/instance_link.dart' show pageChannel;

import 'hand_over.dart';

@JS('canoaBridge')
external JSObject? get _canoaBridge;

/// The extension's page calls; null in any page the extension did not make.
JSObject? get _page => _canoaBridge?.getProperty<JSObject?>('page'.toJS);

HandOverPlatform? platformHandOver() {
  final page = _page;
  if (page == null) return null;
  return HandOverPlatform(
    channel: pageChannel,
    takeName: () => page.callMethod<JSString?>('takeLinkName'.toJS)?.toDart,
    showPage: () async => (await page.callMethod<JSPromise<JSBoolean>>('show'.toJS).toDart).toDart,
  );
}
