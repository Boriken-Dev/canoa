import 'dart:async';
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';
import 'dart:ui' show Size;

import 'package:caney/caney.dart';
import 'package:flutter/widgets.dart' show Widget, runApp;

// In the browser extension a window is the worker's to open, at the extension's own page; elsewhere caney opens one: as another view
// of this app when the page started in multi-view mode (`web/flutter_bootstrap.js`), else as a second copy of the app over a link.

@JS('canoaBridge.client')
external JSString? get _extensionClient;

@JS('canoaBridge.popout.call')
external JSPromise<JSString> _popoutCall(JSString name, JSString args);

@JS('canoaBridge.popout.watch')
external void _popoutWatch(JSFunction callback);

@JS('canoaBridge')
external JSObject? get _canoaBridge;

/// The extension's pop-out bridge; null in any page the extension did not make, which has no `canoaBridge` at all.
JSObject? get _popoutBridge => _canoaBridge?.getProperty<JSObject?>('popout'.toJS);

/// The extension's worker, as the panel reaches it (clients/browser/chromium/bridge.js): it opens a window with `chrome.windows.create`
/// at the extension's own page and tells when a window of the panel's has gone. A window gains nothing from being one: what it may ask
/// of the worker is limited there (clients/browser/chromium/tab-sessions.js).
final class _ExtensionBackend implements WindowBackend {
  _ExtensionBackend() {
    _popoutWatch(((JSNumber id) => _closed.add(id.toDartInt)).toJS);
  }

  final _closed = StreamController<int>.broadcast();

  @override
  String get client => _extensionClient?.toDart ?? 'panel';

  Future<String> _run(String name, List<Object?> args) async {
    try {
      return (await _popoutCall(name.toJS, jsonEncode(args).toJS).toDart).toDart;
    } on Object catch (error) {
      throw StateError('$error'.replaceFirst(RegExp(r'^.*?Error: '), ''));
    }
  }

  @override
  Future<int> open(WindowLaunch launch, Size size) async {
    final session = launch.session ?? launch.args['session'];
    if (session == null) throw StateError('A window needs the session it shows');
    final reply = await _run('open', [session, launch.link, launch.title, launch.args['look'] ?? 'canoa', launch.args['density'] ?? 'normal']);
    return (jsonDecode(reply) as Map)['windowId'] as int;
  }

  @override
  Future<void> focus(String link) => _run('focus', [link]);

  @override
  Future<void> close(String link) => _run('close', [link]);

  @override
  Stream<int> get closed => _closed.stream;
}

void startApp(Widget app) {
  if (_popoutBridge == null) return WindowsHost.run(app);
  // The extension's pages are one view each: the windows are the worker's.
  runApp(
    WindowsHost.wrap(
      app,
      windows: BackendWindows(
        _ExtensionBackend(),
        linkFor: (id) => WindowCopy.connect(WindowLaunch(link: id, kind: '', title: '')),
      ),
    ),
  );
}
