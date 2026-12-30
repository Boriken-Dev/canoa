import 'dart:js_interop';
import 'dart:js_interop_unsafe';
import 'dart:ui_web' as ui_web;

import 'package:web/web.dart' as web;

import '../engine.dart';
import '../values.dart';
import 'engine_web.dart';
import 'scripts.dart';

/// `flutter test` draws with the test fonts: a test loads no engine.
bool get inTest => ui_web.TestEnvironment.instance.forceTestFonts;

/// What feeds an element here: `MediaSource`, or `ManagedMediaSource` where that is all there is.
JSObject? get mediaSource {
  for (final name in const ['MediaSource', 'ManagedMediaSource']) {
    final found = globalContext[name];
    if (found != null) return found as JSObject;
  }
  return null;
}

Future<Plays> platformPlays(Packaging packaging, String? codecs) =>
    Future.value(browserPlays(packaging, codecs));

/// Fetches the library of each of [packagings] that has one, where this browser can be fed by it.
Future<void> platformPrepare(
  Iterable<Packaging> packagings, {
  String Function(PlayerScript)? address,
}) async {
  if (mediaSource == null) return;
  final scripts = {
    for (final packaging in packagings)
      ?switch (packaging) {
        Packaging.hls => PlayerScript.hls,
        Packaging.dash => PlayerScript.dash,
        Packaging.file || Packaging.stream => null,
      },
  };
  await Future.wait([
    for (final script in scripts)
      loadScript(
        script,
        address: address,
      ).then<void>((_) {}, onError: (Object _) {}),
  ]);
}

/// Canonical key for an http or https origin as this browser reads it; null for any other scheme.
String? originKey(Uri address) {
  final scheme = address.scheme.toLowerCase();
  if (scheme != 'http' && scheme != 'https') return null;
  try {
    final origin = web.URL('$address', web.document.baseURI).origin;
    return origin == 'null' ? null : origin;
  } on Object {
    return null;
  }
}

/// Whether two addresses have one origin, as this browser reads them: a host has many ways of being written.
bool sameOrigin(String a, String b) {
  try {
    final base = web.document.baseURI;
    return web.URL(a, base).origin == web.URL(b, base).origin;
  } on Object {
    return false;
  }
}

/// A file by the element's own word, a list or a manifest by what can be fed to it.
Plays browserPlays(Packaging packaging, String? codecs) {
  if (codecs == null) return Plays.unknown;
  switch (packaging) {
    case Packaging.file || Packaging.stream:
      final video = web.document.createElement('video') as web.HTMLVideoElement;
      return switch (video.canPlayType(codecs)) {
        '' => Plays.no,
        'probably' => Plays.yes,
        _ => Plays.unknown,
      };
    case Packaging.hls || Packaging.dash:
      final source = mediaSource;
      if (source == null) return Plays.no;
      final supported = source.callMethod<JSBoolean>(
        'isTypeSupported'.toJS,
        codecs.toJS,
      );
      return supported.toDart ? Plays.yes : Plays.no;
  }
}

PackagingUse platformUse(Packaging packaging) => switch (packaging) {
  Packaging.file || Packaging.stream => const PackagingUse(reads: true),
  Packaging.hls || Packaging.dash =>
    mediaSource == null
        ? const PackagingUse(reads: false)
        : const PackagingUse(
            reads: true,
            movesBetweenSizes: true,
            readsParts: true,
          ),
};

PlayerEngine platformEngine({required Duration aheadToRise}) =>
    BrowserEngine(aheadToRise: aheadToRise);
