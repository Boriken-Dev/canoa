import 'dart:async';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';
import 'dart:ui_web' as ui_web;

import 'package:web/web.dart' as web;

/// The two scripts, from the app's own files.
enum PlayerScript {
  hls('Hls', 'packages/caney_player/assets/hls/hls.min.js'),
  dash('dashjs', 'packages/caney_player/assets/dash/dash.mediaplayer.min.js');

  const PlayerScript(this.global, this.asset);

  /// The name it gives itself on the page.
  final String global;
  final String asset;
}

/// Where a script is fetched: the app's own assets, under its base address.
String assetAddress(PlayerScript script) =>
    ui_web.assetManager.getAssetUrl(script.asset);

/// A script did not come, or is not the library it was to be.
final class ScriptNotLoaded implements Exception {
  const ScriptNotLoaded(this.script);
  final PlayerScript script;
}

final _loading = <PlayerScript, Future<JSObject>>{};

/// The library of [script], fetched once, when first needed; asked for again after it did not come.
Future<JSObject> loadScript(
  PlayerScript script, {
  String Function(PlayerScript)? address,
}) => _loading[script] ??= () {
  final present = globalContext[script.global];
  if (present != null) return Future.value(present as JSObject);
  final done = Completer<JSObject>();
  final element = web.document.createElement('script') as web.HTMLScriptElement;
  void fail() {
    _loading.remove(script);
    element.remove();
    done.completeError(ScriptNotLoaded(script));
  }

  element
    ..src = (address ?? assetAddress)(script)
    ..onload = ((web.Event _) {
      final loaded = globalContext[script.global];
      if (loaded == null) {
        fail();
      } else {
        done.complete(loaded as JSObject);
      }
    }).toJS
    ..onerror = ((web.Event _) => fail()).toJS;
  web.document.head!.append(element);
  return done.future;
}();
