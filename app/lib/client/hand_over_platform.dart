// The hand-over's platform: the extension's pages, which reach each other over a channel of the browser. Elsewhere there is none.
import 'hand_over.dart';
import 'hand_over_stub.dart' if (dart.library.js_interop) 'hand_over_web.dart' as platform;

/// What the hand-over needs of this page; null where the page is no part of the extension, which has no `canoaBridge` to give it.
HandOverPlatform? platformHandOver() => platform.platformHandOver();
