import 'dart:async';
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'local_host.dart';

@JS('canoaBridge')
external JSObject? get _canoaBridge;

JSObject? get _host => _canoaBridge?.getProperty<JSObject?>('host'.toJS);

@JS('canoaBridge.host.status')
external JSPromise<JSString> _status();

@JS('canoaBridge.host.start')
external JSPromise<JSString> _start();

@JS('canoaBridge.host.pair')
external JSPromise<JSString> _pair(JSString pin);

@JS('canoaBridge.host.unpair')
external JSPromise<JSString> _unpair();

@JS('canoaBridge.host.control')
external JSPromise<JSString> _control(JSString method, JSString params);

@JS('canoaBridge.host.watch')
external JSPromise<JSString> _watch(JSString language, JSFunction heard);

@JS('canoaBridge.host.unwatch')
external void _unwatch(int id);

/// The extension's bridge to the local Canoa; null in any page the extension did not make, which has no `canoaBridge` at all.
LocalHostBridge? platformLocalHostBridge() => _host == null ? null : _WebLocalHostBridge();

final class _WebLocalHostBridge implements LocalHostBridge, LocalHostPushes {
  Future<LocalHostView> _view(JSPromise<JSString> call) async => LocalHostView.fromJson((await call.toDart).toDart);

  @override
  Future<LocalHostView> status() => _view(_status());

  @override
  Future<LocalHostView> start() => _view(_start());

  @override
  Future<LocalHostView> pair(String pin) => _view(_pair(pin.toJS));

  @override
  Future<LocalHostView> unpair() => _view(_unpair());

  @override
  Future<Stream<String>> watch(String? language) async {
    int? id;
    final pushes = StreamController<String>(onCancel: () {
      if (id case final held?) _unwatch(held);
    });
    // The worker says `null` when its link ends.
    void heard(JSString? line) {
      if (pushes.isClosed) return;
      if (line == null) {
        unawaited(pushes.close());
      } else {
        pushes.add(line.toDart);
      }
    }

    final said = jsonDecode((await _watch((language ?? '').toJS, heard.toJS).toDart).toDart) as Map<String, Object?>;
    final refused = said['error'];
    if (refused is Map) throw LocalHostRefused((refused['code'] as num?)?.toInt() ?? -32000, '${refused['message']}');
    id = (said['id']! as num).toInt();
    return pushes.stream;
  }

  @override
  Future<Object?> control(String method, Map<String, Object?> params) async {
    final said = jsonDecode((await _control(method.toJS, jsonEncode(params).toJS).toDart).toDart) as Map<String, Object?>;
    final refused = said['error'];
    if (refused is Map) throw LocalHostRefused((refused['code'] as num?)?.toInt() ?? -32000, '${refused['message']}');
    return said['result'];
  }
}
