# caney: API header

The shared Flutter app framework of Boriken Dev: multiple windows and a sign-in screen, one package. Import `package:caney/caney.dart` (everything),
`package:caney/windows.dart` (the windows alone) or `package:caney/sign_in.dart` (the sign-in screen alone). Flutter `main` with windowing on; not on pub.dev, depend on a
git commit. `tool/flutter.lock` names the Flutter commit it is built and tested against.

## Windows

```dart
enum WindowPlacement { auto, window, tab, inline }
enum WindowRefusal { inline, unavailable, blocked }
enum WebWindowMode { auto, views, copies }

class WindowRequest {
  const WindowRequest({
    required String kind,            // what the window shows ('run'); a second copy is told it
    required String title,
    required WidgetBuilder builder,  // draws the window, in this isolate, from this app's objects
    Size size = const Size(960, 720),
    Uri? location,                   // only a second copy of the app uses it, resolved against the page's address
    Map<String, String> args = const {},
    WindowPlacement placement = WindowPlacement.auto,
    VoidCallback? onClosed,          // once, whoever closed the window
  });
}

abstract interface class AppWindows implements Listenable {
  static AppWindows of(BuildContext context);        // asserts there is one
  static AppWindows? maybeOf(BuildContext context);
  bool get available;                                // can this platform open a window of its own
  bool get drawsWidgets;                             // false for a second copy of the app
  List<AppWindowHandle> get windows;                 // oldest first
  WindowRefusal? get lastRefusal;                    // why the last open returned null; null after one that opened
  AppWindowHandle? open(WindowRequest request);      // synchronous; null means: show the content inline
  Widget host(Widget app);
  void dispose();                                    // closes every window
}

abstract interface class AppWindowHandle {
  String get id; WindowRequest get request;
  WindowPlacement get placement;                     // window or tab: what actually opened
  String get title; Size get size;                   // Size.zero once gone
  bool get isClosed; Future<void> get closed;
  WindowLink? get link;                              // only a second copy of the app has one
  void setTitle(String title); void setSize(Size size);
  void activate();                                   // a browser may ignore it
  void close();                                      // twice does nothing; never stops what the window showed
}

abstract final class WindowsHost {
  static Widget wrap(Widget app, {AppWindows? windows, WebWindowMode webMode = WebWindowMode.auto});
  static void run(Widget app, {WebWindowMode webMode = WebWindowMode.auto, MainWindow? mainWindow});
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
- `wrap` disposes windows it made, and leaves one it was given. Changing `webMode` closes the windows and opens the platform's again.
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

- Start the engine in multi-view mode with `tool/web/flutter_bootstrap.js` (copy it to the app's `web/`). It sets
  `window.caneyMultiView`, `caneyApp` (the engine's `FlutterApp`) and `caneyMainView`. Without it, or in a frame, or in a browser
  with no `navigator.userAgentData` (the shims were measured in Chromium only), the page is one view and `webMode` `auto` falls
  back to `copies`. `?caney_windows=copies|views` overrides the check.
- `WebWindowMode.views` needs Flutter's windowing on in the web build and the multi-view start; otherwise windows are
  unavailable. `copies` opens the app again at `request.location` with a `WindowLaunch` in the address; a request with no
  `location` cannot use it.
- `WebWindowingOwner(ViewWindowFactory)` is Flutter's `WindowingOwner` for a browser: `WindowController` opens a pop-up (or a tab)
  and adds a view to it, a dialog, popup or tooltip controller throws `UnsupportedError`. `WindowsHost` installs it; do not.
  `ViewWindowFactory.open` returns null when the browser blocked the window and the owner throws `WindowBlockedException`.
- Shims in a pop-up view (`web_views.dart`): keys re-dispatched on the opener's window (Tab is always prevented in the pop-up, a
  key the framework handled is prevented whenever the engine cancels the copy, which is a microtask after the dispatch; every other
  key keeps the browser's behaviour, so a text field's paste key pastes natively and an app that reads the clipboard for it pastes once),
  `selectionchange` forwarded, `instanceof` widened for `KeyboardEvent`, `CompositionEvent`, `InputEvent`, `PointerEvent`,
  `HTMLInputElement` and `HTMLTextAreaElement`, the opener's `activeElement` following the window focused last, and
  `visibilityState` and `requestAnimationFrame` served from a visible pop-up while the opener is hidden.
  Not fixed by any shim: the device pixel ratio of a pop-up on a screen of another scale (a view reports the opener's).
- A pop-up closed by the person, `handle.close()` and the opener's `pagehide` all end the window: `onClosed` runs once, the view
  is removed in the frame after its widget left the tree, and the opener's `pagehide` closes every pop-up.
- Measured with `tool/browser_test` (headless): Chromium 156 on Linux, Chrome 159 and Edge 159 on Windows. Not measured: Firefox,
  Safari, a headed run (`document.hasFocus`), a screen of another scale.

## The fallback

```dart
class WindowLaunch {
  const WindowLaunch({required String link, required String kind, required String title, String? session, Map<String, String> args = const {}});
  factory WindowLaunch.of(WindowRequest request, String link, {String? session});
  Map<String, String> toQuery();  Uri applyTo(Uri location);  static WindowLaunch? fromUri(Uri uri);
  String encode();                static WindowLaunch? decode(String text);
}
abstract interface class WindowLink {   // JSON objects, both ways; only the two ends know the name
  Stream<Map<String, Object?>> get messages;  void send(Map<String, Object?> message);  Future<void> close();
}
abstract class StringWindowLink implements WindowLink { void write(String text); Future<void> release(); void receive(String? text); }
final class MemoryWindowLink implements WindowLink { static (MemoryWindowLink, MemoryWindowLink) pair(); }
String newWindowLinkId();

abstract interface class WindowBackend {  // a host that owns windows: a browser extension's worker
  String get client;                      // only 'panel' opens windows
  Future<int> open(WindowLaunch launch, Size size);  Future<void> focus(String link);  Future<void> close(String link);
  Stream<int> get closed;
}
final class BackendWindows extends AppWindowList {
  BackendWindows(WindowBackend backend, {required WindowLink Function(String id) linkFor, String Function()? newLinkId});
  BackendWindow? open(WindowRequest request);   // the window is made after this returns: await BackendWindow.opened
}

abstract final class WindowCopy {   // what a page that is a second copy of the app does
  static WindowLaunch? get launch;  static WindowLink connect(WindowLaunch launch);
  static void prepare(WindowLaunch launch);  static void closeSelf();  static bool get openerGone;
}
```

- A second copy is the app started at an address with `caney_window=<link>` (and `caney_kind`, `caney_title`, `caney_args`,
  `caney_session`). The app checks `WindowCopy.launch` before it starts and draws what `kind` names, with the link to its opener.
  `BroadcastChannel` links are named `caney.window/<link>` and carry JSON text.
- A second copy has no shared state with its opener: whatever must be shared goes over the link.

## Also public

`AppWindowList` (a `ChangeNotifier` that keeps the list: `track`, `refuse`), `AppWindowsScope`, `InlineWindows`
(`reason: WindowRefusal.unavailable`), `ViewWindowBackend`, `ViewWindowFactory`, `ViewWindowSpec`, `WindowBlockedException`.

## Gotchas

- Flutter's windowing API is `@internal` and changes between commits. One file, `lib/src/windows/seam.dart`, imports it;
  `test/window_seam_test.dart` fails when another does. After a Flutter bump run `flutter test` and `tool/browser_test`.
- `flutter test` runs with windowing on only when `FLUTTER_WINDOWING=true` (or `flutter config --enable-windowing`) is set.
- A window's `builder` runs in the window's own view, below the app's `ViewAnchor`: it sees what is above the app (`AppWindows`),
  not the app's own `MaterialApp` or `WidgetsApp`.
