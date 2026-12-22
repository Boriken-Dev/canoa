# caney: API header

The shared Flutter app framework of Boriken Dev: multiple windows and a sign-in screen, one package. Import `package:caney/caney.dart` (everything),
`package:caney/windows.dart` (the windows alone) or `package:caney/sign_in.dart` (the sign-in screen alone). Flutter `main` with windowing on; not on pub.dev, depend on a
git commit. `tool/flutter.lock` names the Flutter commit it is built and tested against.

## Windows

```dart
enum WindowPlacement { auto, window, tab, inline }
enum WindowRefusal { inline, unavailable, blocked }
enum WebWindowFallback { engine, frame, start, windowing }

class WindowRequest {
  const WindowRequest({
    required String kind,            // what the window shows ('run')
    required String title,
    required WidgetBuilder builder,  // draws the window, in this isolate, from this app's objects
    Size size = const Size(960, 720),
    Map<String, String> args = const {},
    WindowPlacement placement = WindowPlacement.auto,
    VoidCallback? onClosed,          // once, whoever closed the window
  });
}

abstract interface class AppWindows implements Listenable {
  static AppWindows of(BuildContext context);        // asserts there is one
  static AppWindows? maybeOf(BuildContext context);
  bool get available;                                // can this platform open a window of its own
  List<AppWindowHandle> get windows;                 // oldest first
  WindowRefusal? get lastRefusal;                    // why the last open returned null; null after one that opened
  WebWindowFallback? get webFallback;                // why a browser page's windows are not views; null where they are, and off the web
  AppWindowHandle? open(WindowRequest request);      // synchronous; null means: show the content inline
  Widget host(Widget app);
  void dispose();                                    // closes every window
}

abstract interface class AppWindowHandle {
  String get id; WindowRequest get request;
  WindowPlacement get placement;                     // window or tab: what actually opened
  String get title; Size get size;                   // Size.zero once gone
  bool get isClosed; Future<void> get closed;
  void setTitle(String title); void setSize(Size size);
  void activate();                                   // a browser may ignore it
  void close();                                      // twice does nothing; never stops what the window showed
}

abstract final class WindowsHost {
  static Widget wrap(Widget app, {AppWindows? windows});
  static void run(Widget app, {MainWindow? mainWindow});
}
class MainWindow { const MainWindow({required Size size, required String title, VoidCallback? onClosed}); }
```

- `open` is synchronous: a browser opens a pop-up only inside the click that asked, so call it from the handler and `await`
  nothing first.
- `placement`: `auto` is a native window on the desktop, a browser window that is another view of the running app on the web, and
  null elsewhere. `tab` is a browser tab on the web and a window elsewhere. `inline` never opens: `open` returns null.
- `WindowsHost.wrap` is for the stock runner: its one view is the main window and the windows are drawn beside the app
  (`ViewAnchor`), so a window's `builder` sees what is above the app and not the app's own `Theme` or `Directionality`: wrap its
  content in the app's. `run` with `mainWindow` makes the main window in Dart, as Flutter's `WindowManager` does, and exits the
  app when it closes unless `onClosed` says otherwise. `run` calls `WidgetsFlutterBinding.ensureInitialized`.
- `wrap` disposes windows it made, and leaves one it was given.
- Closing the main window of a `wrap`ped app is the platform's business; closing any other closes only that window.

## Sign in

`package:caney/sign_in.dart` (also in `caney.dart`): one sign-in screen for every product, over data and callbacks; it knows no routes.
It draws with `package:material_ui` and follows the surrounding `Theme` (light or dark).

```dart
class SignInScreen extends StatefulWidget {
  SignInScreen({
    required List<SignInMethod> methods,   // in order; at least one; each needs its callback
    required SignInCallbacks callbacks,
    required SignInBrand brand,
    SignInStep step = const SignInStep.first(),
    SignInBackground? background,
    SignInStrings strings = const SignInStrings(),   // every text the screen shows, English by default
    List<String> accountHints = const [AutofillHints.username],   // e.g. [AutofillHints.email, AutofillHints.username]
    SignInNotice? notice,                            // shown above the button at the start (a refusal reason learned earlier); a new value replaces it
    VoidCallback? onSignedIn,                        // after SignedIn and finishAutofillContext
    PasskeyAuthenticator? passkeys,                  // PasskeyAuthenticator.platform when null
  });
}
enum SignInMethodKind { password, certificate, totp, recoveryCode, passkey }   // .id: 'password', 'certificate', 'totp', 'recovery_code', 'passkey'; static fromId(String) -> kind or null
class SignInMethod { const SignInMethod(SignInMethodKind kind, String label); }
class SignInStep { const SignInStep.first(); const SignInStep.next({required String account}); }
class SignInBrand { const SignInBrand({required String name, ImageProvider? mark, Widget? wordmark, Color? accent}); }
// mark: 56 px image; wordmark: a widget drawn under it in place of the visible name text (screen readers still read `name`);
// the panel's heading is `strings.heading` ('Sign in'), a semantics header, under the brand.

class SignInCallbacks {   // one per method; each returns (or Futures) a SignInResult
  const SignInCallbacks({
    FutureOr<SignInResult> Function(String account, String password)? password,
    FutureOr<SignInResult> Function(String account, String code)? totp,
    FutureOr<SignInResult> Function(String account, String code)? recoveryCode,
    FutureOr<SignInResult> Function(String? account)? certificate,                      // "try again": nothing is entered
    FutureOr<SignInResult> Function(String? account, PasskeyAuthenticator auth)? passkey,
    VoidCallback? startAgain,   // when set, a "start again" action shows on a SignInStep.next step
  });
}
sealed class SignInResult;
final class SignedIn;                                              // finishes autofill (save), calls onSignedIn
final class SignInNotice { const SignInNotice({required String message, SignInNoticeAction? action, bool error = true}); }   // equal by message, error, action.label
final class SignInNoticeAction { const SignInNoticeAction({required String label, required VoidCallback onPressed}); }   // a text button inside the notice
final class SignInRefused { const SignInRefused(String message, {SignInNoticeAction? action}); } // an inline notice above the button, secret cleared
final class SignInWait { const SignInWait(int seconds, {String? message}); }   // counts down, takes no attempt meanwhile
final class SignInNextStep { const SignInNextStep(List<SignInMethod> methods, {String? account}); }   // account named, methods replaced
```

- Methods are centred tabs; a picker replaces them below `signInNarrowWidth` (480) logical pixels of screen or past `signInMostTabs` (4).
- A callback that throws shows `strings.failed`. A `PasskeyCancelled` thrown from the passkey callback shows `strings.passkeyCancelled`, not an error.
- Fields carry `AutofillHints` inside one `AutofillGroup`: the account field `accountHints`, the password `password`, a code
  `oneTimeCode`; the account field is asked only in `SignInStep.first`, for password, code and recovery code. The password field has a
  show/hide button (`strings.showPassword`, `hidePassword` as tooltip and semantics label).
- The submit button is off while a field the current method needs is empty (the account where asked, the password or code); it follows
  the controllers, so typing and a password manager's fill both enable it. Nothing says "enter it": the empty case cannot be pressed.
- Messages (a refusal, a wait, a failure, "Signed in.", `notice`) are one notice above the button, in a live region screen readers
  announce; errors on the theme's error container, the rest on the secondary container. A `SignInNotice.action` or `SignInRefused.action`
  is a text button under the message, focusable and announced as a button; the app handles it (for example opening a code setup page).
  A new action closure with the same label does not reset a notice shown.
- `SignInCallbacks.startAgain` shows a "start again" button (`strings.startAgain`) on a next step: it calls the app and, on a screen
  that began at the first step, returns to it with the methods given. A screen the app started on a next step stays until the app
  passes its first step.
- Passkeys: `PasskeyAuthenticator { bool get available; Future<PasskeyAssertion> get(PasskeyRequest) }`. `platform` is, on the web,
  `navigator.credentials.get` (`package:web`); on Windows, webauthn.dll's `WebAuthNAuthenticatorGetAssertion` through `dart:ffi` (no
  plugin; `available` is whether the DLL has the calls; the call blocks until the person answers Windows Hello's dialog, so it runs
  on its own isolate; `PasskeyCancelled` for `NTE_USER_CANCELLED`, `ERROR_CANCELLED` and `NTE_NOT_FOUND`, any other HRESULT is a
  `WebAuthnError`); on macOS, AuthenticationServices through caney's macOS plugin (`macos/`, channel `caney/passkeys`; `available` is
  true, a build without the plugin throws `UnsupportedError`); on Linux `available` is false, the tab says passkeys are not available
  and the button is off.
  `PasskeyRequest` and `PasskeyAssertion` carry WebAuthn's fields as base64url strings, no JSON: the app fetches the challenge, builds
  the request, and posts what it chooses of the assertion. A desktop request must name `rpId` (no page host to default to).
  `PasskeyRequest.origin` (default `https://<rpId>`) is the origin Windows' `clientDataJSON` states, the one the server expects; the
  browser and macOS state their own. `timeout` is honoured on the web and Windows (60 s when null there), not on macOS.
  macOS needs the app's Associated Domains entitlement `webcredentials:<rpId>` and the relying party's `apple-app-site-association`
  (macOS 12 or later). The Windows ceremony asks for a user-verification requirement and any passkey for the site; extensions,
  attachment and hybrid transports are not set.
- Background, as data:

```dart
class SignInBackground {
  const SignInBackground({ImageProvider? image, SignInSvg? svg, BoxFit fit = BoxFit.cover, Alignment alignment = Alignment.center,
      double scrim = 0.35, Color? tint, SignInGradient? gradient, double panelOpacity = 0.92, Widget? label});
  SignInBackground.asset(String name, {String? package, ...});   SignInBackground.network(Uri uri, ...);   // same options
  SignInBackground.svgAsset(String name, {String? package, AssetBundle? bundle, Map<String, SignInColour> colours = const {}, ...});
  SignInBackground.svgString(String source, {Map<String, SignInColour> colours = const {}, ...});   // same options as asset
  const SignInBackground.gradient(SignInGradient gradient, {Widget? label});
}
const double signInLabelMaxWidth = 320, signInLabelMaxHeight = 48;
typedef SignInColour = Color Function(ColorScheme scheme);
class SignInSvg { const SignInSvg.asset(...); const SignInSvg.string(...); final Map<String, SignInColour> colours; }   // what `svg` holds
String recolourSvg(String svg, Map<String, Color> colours);   // sentinel -> '#rrggbb', one pass, any case, never inside a longer hex
class SignInGradient { const SignInGradient({required List<Color> light, required List<Color> dark}); }   // two or more each
double panelOpacityFor({required Color surface, required Color text, required double opacity, double minimum = 4.5});
double contrastRatio(Color a, Color b);
```

  The text never sits on the picture: it sits on a panel of the theme's surface at `panelOpacity`, raised by `panelOpacityFor` until
  text on it has 4.5:1 against both black and white below it. `scrim` darkens (dark theme) or lightens (light) the picture, `tint` is laid
  under the scrim, `gradient` shows while the picture loads, when it fails and when there is none. The picture fades in over 300 ms
  unless `MediaQuery.disableAnimations`. On the web the page's content policy usually allows only its own origin for the image: pass an
  address there or an asset.
- `label` (a picture's credit or title) is drawn at the lower start corner in a slot of at most `signInLabelMaxWidth` by
  `signInLabelMaxHeight`, on a small panel of the theme's surface whose opacity `panelOpacityFor` raises to 4.5:1; it is left out when
  that slot would touch the sign-in panel (a small window, or a panel that scrolls). Mirrored in right-to-left.
- SVG (`flutter_svg`): the drawing is made in sentinel colours (`#a00001`, `#a00002`, ...) and `colours` maps each sentinel to a function of
  the surrounding `ColorScheme`, so one drawing serves light and dark and scales to any window; a colour not in the map stays as drawn.
  The text is recoloured once per distinct set of resolved colours (a theme change), never per frame, and a rebuild with the same scheme
  reuses the string. The panel, `scrim`, `tint`, `gradient` and reduced-motion rules are those of a raster picture (an asset fades in;
  a string does not). A drawing that is missing or does not parse paints nothing and the gradient shows. `svgAsset` reads `bundle`, or
  the surrounding `DefaultAssetBundle`.
- The screen renders in the test font under `flutter test`; `test/goldens/` shows layout and colour, not letterforms. Regenerate with
  `flutter test test/sign_in_golden_test.dart --update-goldens`. `test/passkey_web_test.dart` runs in a browser:
  `flutter test --platform chrome test/passkey_web_test.dart` (`CHROME_EXECUTABLE`). `test/passkey_desktop_test.dart` runs the
  Windows and macOS mappings against stand-ins everywhere; its webauthn.dll structure tests run on Windows only. A real assertion needs a
  person at Windows Hello, so no test makes one.

## The web

- Start the engine in multi-view mode with `tool/web/flutter_bootstrap.js` (copy it to the app's `web/`, with the files of "The page" below). It sets
  `window.caneyMultiView`, `caneyApp` (the engine's `FlutterApp`), `caneyMainView` and `caneyViewsReason` (`views`, `engine` or `frame`).
  It starts views only in an engine on its list (`measuredEngines`: `["Chromium", "Gecko"]`): Chromium by `navigator.userAgentData.brands`
  (Chrome and Edge), and Gecko by `typeof window.mozInnerScreenX === "number" && CSS?.supports?.("-moz-orient", "vertical")` (Firefox and
  other Gecko browsers such as LibreWolf, Waterfox, Zen and Tor Browser; false in Chromium, WebKit/Safari and Firefox on iOS). A page sets
  `window.caneyViewEngines` before the bootstrap to name others or drop one. Without the bootstrap, in an engine not on the list (Safari),
  or in a frame, the page is one view and `AppWindows.open` returns null (`lastRefusal` `unavailable`). `?caney_windows=views` asks for views
  in an engine not on the list (not in a frame).
- `AppWindows.webFallback` says why a browser page has no views; null where its windows are views, and off the web. What an app may do:
  - `engine`: the browser's engine is not on the list. The app shows content inline, or adds the engine to
    `window.caneyViewEngines` after measuring it itself.
  - `frame`: the page is in a frame, where the shims do not apply. Show content inline.
  - `start`: the engine was not started in multi-view mode: no bootstrap of caney's, or one without the check (an app's own must set
    the `caney…` values above). Copy the current bootstrap.
  - `windowing`: Flutter's windowing is not on in this web build; `flutter config --enable-windowing` and build again.
  `InlineWindows(webFallback:)` and `AppWindowList.webFallback` carry it for windows an app makes itself.
- `WebWindowingOwner(ViewWindowFactory)` is Flutter's `WindowingOwner` for a browser: `WindowController` opens a pop-up (or a tab)
  and adds a view to it, a dialog, popup or tooltip controller throws `UnsupportedError`. `WindowsHost` installs it; do not.
  `ViewWindowFactory.open` returns null when the browser blocked the window and the owner throws `WindowBlockedException`.
- Shims in a pop-up view (`web_views.dart`): keys re-dispatched on the opener's window (Tab is always prevented in the pop-up, a
  key the framework handled is prevented whenever the engine cancels the copy, which is a microtask after the dispatch; every other
  key keeps the browser's behaviour, so a text field's paste key pastes natively and an app that reads the clipboard for it pastes once),
  `selectionchange` forwarded, `instanceof` widened for `KeyboardEvent`, `CompositionEvent`, `InputEvent`, `PointerEvent`,
  `HTMLInputElement` and `HTMLTextAreaElement`, the opener's `activeElement` following the window focused last,
  `visibilityState` and `requestAnimationFrame` served from a visible pop-up while the opener is hidden, and `navigator.clipboard`
  `readText`/`writeText` calls refused with `NotAllowedError` retried from the focused activated pop-up (for Firefox, which requires
  transient user activation in the calling document).
- Device pixel ratio (`WindowRatio`, installed by `WindowsHost.run` before the page's view exists): the engine keeps one ratio for the whole
  page (it reads the opener's `window.devicePixelRatio` for every view, and hears a change through `matchMedia('(resolution: <n>dppx)')`
  on the opener), so a view cannot have its own. The page's ratio is that of **the window in use**: the opener or the pop-up last
  focused, pressed (`pointerdown`) or opened, each at its own screen's ratio, followed while the window is open (media query of that
  window, `resize`, and a read every 250 ms while a pop-up is open, since a browser may not say a change). When the window in use closes,
  the opener's ratio is back. With two windows on two screens at once, the one being used is sharp and the other is drawn at its ratio:
  blurry if its screen is denser, sharp but costlier if it is not. Layout and input are in CSS pixels and do not move or change on a
  switch. `window.devicePixelRatio` of the opener answers for the window in use. A `matchMedia` query written exactly
  `(resolution: <n>dppx)` (an optional space after the colon) is answered by `WindowRatio` for any code on the page, the engine's or an
  app's: it says `change` (a `MediaQueryListEvent` with `matches` and `media`) each time its own `matches` flips, both ways, and not
  when it does not; `addEventListener` (with `once`), `removeEventListener`, `onchange`, `addListener` and `removeListener` work. A
  query is held from its first listener to its last, so the engine's (it listens `once` and asks again after each change) is let go on
  each change and a query nobody listens to is never held: a page open for days collects none. Any other form of the question
  (`(resolution:2dppx)`, `(-webkit-device-pixel-ratio: 2)`, `min-resolution`, `max-resolution`, `dpi`) goes to the browser's own, which
  answers for the opener. Measured with the target's scale emulated through
  the protocol (2 and 1.25 for the pop-up, 1 for the opener): the canvas has one pixel per device pixel, and a tap, a drag and typing
  land in the right place in both windows. Not measured: a real second screen. Installed after the page's view exists
  (`WindowsHost.wrap` in multi-view mode) the engine's first subscription is the browser's own and the first change is not followed.
- A pop-up closed by the person, `handle.close()` and the opener's `pagehide` all end the window: `onClosed` runs once, the view
  is removed in the frame after its widget left the tree, and the opener's `pagehide` closes every pop-up.
- Wasm: windows, the pop-up view, the page's reasons and the first paint were run on `flutter build web --release --wasm` (Skwasm) in
  Chrome 159 on Windows: `popup_view.mjs` 34 of 34, `views_reason.mjs` 7 of 7, `first_paint.mjs` 6 of 6, the same as the JavaScript build then (Chrome and
  Edge 159: 34, 7 and 6). Nothing was found not to work. Windows and documents are compared as JavaScript objects (`===`, `sameObject`), so
  the comparison is the same in both builds. Serve `.mjs` as `text/javascript` (a Wasm build loads `main.dart.mjs` as a module), and, for
  Skwasm's threads, the cross-origin isolation headers; without them it runs single-threaded and warns. Not run on Wasm: Edge, Firefox.
- Measured with `tool/browser_test` (headless):
  - Chromium: Chromium 156 on Linux, Chrome 159 and Edge 159 on Windows (`cdp.mjs`: `popup_view.mjs` 37 of 37, `views_reason.mjs` 6 of 6,
    `first_paint.mjs` 6 of 6).
  - Gecko: Firefox 162.0.2 on Windows (`bidi.mjs` over WebDriver BiDi: `popup_view.mjs` 34 of 34 measurable cases pass, 3 IME
    composition cases are not measurable because WebDriver BiDi has no composition command; `views_reason.mjs` 6 of 6; `first_paint.mjs`
    6 of 6).
  - WebKit (Safari, and all iOS browsers): not measured; stopped by `engine` in `viewsReason`.
  A headless browser reports every window focused and fires no focus event on `bringToFront`, so the tests press the pointer in a window
  to make it the one in use. Also not measured: a headed run (`document.hasFocus`), IME composition in Firefox, a real screen of another
  scale (the scale is emulated).

## The page

A page built with caney copies four files from `tool/web/` to the app's `web/`: `flutter_bootstrap.js`, `caney_splash.css`,
`caney_splash.js`, and the splash block of `index.html` (`tool/web/index.html` is an example; the block sits between its
`<!-- caney splash -->` comments, with the stylesheet `<link>` in the head and the script before the bootstrap's).

- **Splash.** The block is in the page's first bytes, so it shows before any script of the build arrives, and `caney_splash.js` removes it
  on `flutter-first-frame` (captured on the `window`, so multi-view mode as well). No inline script, no inline style, no `style=`.
  The mark is the app's: put an `<img>` or an inline `<svg>` in `.caney-splash-mark` (a 72 px slot; an `<svg>` takes `--caney-splash-mark`
  as its fill). Colours are the custom properties `--caney-splash-bg`, `-fg`, `-mark`, `-track`, `-bar`, light and dark by
  `prefers-color-scheme`; set them in the page's own stylesheet to take the app's. `prefers-reduced-motion` stops the animation. The text
  (`<p role="status" aria-live="polite">`) is a live region.
- **Progress.** The hint steps through the stages the loader reports: the app's script has arrived (40%), the engine runs (70%), the app's
  `main()` has run (90%); until the first, the bar sweeps. It is not a fraction of bytes: the loader fetches the main script itself and does
  not report its progress, and a second request for the same file to measure it would download it twice. The bootstrap dispatches
  `caney-load` on the `window` with `detail` `script`, `engine` or `app`; the splash's `data-text-script`, `data-text-engine` and
  `data-text-app` attributes are the words shown at each (the block's own text before the first).
- **Engine files.** The bootstrap gives the loader and `initializeEngine` `canvasKitBaseUrl` = `canvaskit/` and `fontFallbackBaseUrl` =
  `assets/fonts/fallback/`, each resolved against `document.baseURI`, so under `<base href="/app/">` they are `/app/canvaskit/` and
  `/app/assets/fonts/fallback/`. Flutter's own CDN defaults (Google's) are opt-in: `<meta name="caney-engine-source" content="cdn">` in the
  page's `<head>`. Any other value, or none, is the build's files.
- **Fallback fonts.** `flutter build web` ships `canvaskit/` but no `assets/fonts/fallback/`. The engine asks there, in the paths of Google's
  font host without its `/s/` (`notosans/v36/<name>.ttf`, `roboto/v32/<name>.woff2`); it asks only for a script the app's own fonts lack
  (a glyph of Japanese text, an emoji). `dart tool/web/fallback_fonts.dart --from <folder> --to build/web [--flutter <root>] [--strict]`
  copies those files from a folder the app names, which holds them under those paths, to `<to>/assets/fonts/fallback/`; it downloads
  nothing and reads the list from the Flutter SDK it runs with (728 files for the pinned Flutter), so it is right for that Flutter.
  A file the folder lacks is listed, and `--strict` exits 1. Where a file is absent the engine gets a 404, logs a warning, and the
  glyphs it would have given show as the missing-glyph box; text the app's own fonts cover is not affected. Font files are not in
  this package.
- **`servedBase()`.** `package:caney/web.dart` (also in `caney.dart`): `Uri? servedBase()`. On the web the document's base address
  (`document.baseURI`, so a `<base href>` counts) as a folder: ending in `/`, no query, no fragment (a base naming a file gives its
  folder). Null off the web.
- **Content security policy.** `tool/web/content_security_policy.txt` is the policy of the test app, and the test app (`tool/browser_test/first_paint.mjs`)
  is served under `/some/prefix/` with it, with every request outside its origin blocked: it paints its first frame, the browser reports
  no violation and no request leaves the origin. In Chrome 159 and Edge 159:

  ```
  default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; style-src-elem 'self' 'unsafe-inline'; font-src 'self'; connect-src 'self'; img-src 'self' data: blob:; worker-src 'self' blob:; base-uri 'self'; form-action 'none'
  ```

  `wasm-unsafe-eval` is for CanvasKit's WebAssembly; `'unsafe-inline'` for `<style>` elements only, since the engine writes its own
  `<style>` elements into the page (without it the browser refuses them and logs a violation, though the page still paints). Nothing of
  Google's is needed. With `caney-engine-source` `cdn` the engine asks `https://www.gstatic.com` (CanvasKit) and `https://fonts.gstatic.com`
  (fallback fonts), so the policy must name them in the directives that load them (`script-src`, `connect-src`, `font-src`); only that the
  engine asks there is measured, not a full paint under such a policy. An app's own images, fonts and API belong in the matching
  directives. Measured in headless Chrome and Edge only.

## Also public

`AppWindowList` (a `ChangeNotifier` that keeps the list: `track`, `refuse`), `AppWindowsScope`, `InlineWindows`
(`reason: WindowRefusal.unavailable`), `ViewWindowBackend`, `ViewWindowFactory`, `ViewWindowSpec`, `WindowBlockedException`.

## Gotchas

- Flutter's windowing API is `@internal` and changes between commits. One file, `lib/src/windows/seam.dart`, imports it;
  `test/window_seam_test.dart` fails when another does. After a Flutter bump run `flutter test` and `tool/browser_test`.
- `flutter test` runs with windowing on only when `FLUTTER_WINDOWING=true` (or `flutter config --enable-windowing`) is set.
- A window's `builder` runs in the window's own view, below the app's `ViewAnchor`: it sees what is above the app (`AppWindows`),
  not the app's own `MaterialApp` or `WidgetsApp`.
