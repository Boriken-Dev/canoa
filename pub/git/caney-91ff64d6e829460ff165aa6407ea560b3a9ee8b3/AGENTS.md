# caney: API header

The shared Flutter app framework of Boriken Dev: multiple windows, a sign-in screen, the pieces of a shell, files and links from any window, a player's picture in any window and a link between two running instances, one package. Import `package:caney/caney.dart` (everything),
`package:caney/windows.dart` (the windows alone), `package:caney/sign_in.dart` (the sign-in screen alone), `package:caney/shell.dart` (the shell's pieces alone), `package:caney/window_files.dart` (files and links alone), `package:caney/command_line.dart` (a command to copy alone), `package:caney/notify.dart` (notices alone), `package:caney/playback.dart` (a player's picture alone), `package:caney/instance_link.dart` (a link between two instances alone): import what the app uses. Flutter `main` with windowing on; not on pub.dev, depend on a
git commit. `tool/flutter.lock` names the Flutter commit it is built and tested against.

## Windows

```dart
enum WindowPlacement { auto, window, tab, inline }
enum WindowRefusal { inline, unavailable, blocked }
enum WebWindowFallback { engine, frame, start, windowing, app }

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
  ValueListenable<bool> get attended;                // whether any window of the app has the keyboard focus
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

abstract interface class WindowFullscreen implements ValueListenable<bool> {   // value: what the window says, not what was asked
  static WindowFullscreen? of(BuildContext context);  // the window this widget is in; null where it cannot be asked
  void request(bool on, {Display? display});          // may be refused: value stays, nothing is thrown
}
```

- `open` is synchronous: a browser opens a pop-up only inside the click that asked, so call it from the handler and `await`
  nothing first.
- `placement`: `auto` is a native window on the desktop, a browser window that is another view of the running app on the web, and
  null elsewhere. `tab` is a browser tab on the web and a window elsewhere. `inline` never opens: `open` returns null.
- `WindowsHost.wrap` is for the stock runner: its one view is the main window and the windows are drawn beside the app
  (`ViewAnchor`), so a window's `builder` sees what is above the app and not the app's own `Theme` or `Directionality`: wrap its
  content in the app's. `run` with `mainWindow` makes the main window in Dart, as Flutter's `WindowManager` does, and exits the
  app when it closes unless `onClosed` says otherwise. `run` calls `WidgetsFlutterBinding.ensureInitialized`.
- **Full screen** is the window's own: `WindowFullscreen.of` finds the one of the window the widget is drawn in, so a panel that moved out to a window
  asks that window; ask again after a move. One window has one. It is null on a phone and in the main window a stock desktop runner makes
  (`run` with a `mainWindow` makes one that can). Listeners hear a change made by the person or the system too. `display` is honoured by Flutter on
  Windows only. In a browser it is the document's: the request has to come from the click or key itself, the browser's own F11 is not seen, and it is
  null where the page may not (`fullscreenEnabled`). `PanelPlacement.fullScreen` is another thing: a panel over the frame, inside the window.
  Measured with `tool/browser_test/fullscreen.mjs` (the test app with `?fullscreen`; 5 cases, headless) in Chrome 159, Edge 159 and Firefox 162, and on
  Windows 11 ARM64 with the desktop test app (`CANEY_DESKTOP_MAIN=dart CANEY_DESKTOP_FULLSCREEN=FOLDER`; 30 points twice): the main window and an opened
  one fill the screen and return to their size. Flutter tells of the change there before the window says it, so listeners are told once it does. Not
  measured: Linux, macOS, two displays.
- `wrap` disposes windows it made, and leaves one it was given.
- On macOS `wrap` offers no windows (`open` gives null, `lastRefusal` `unavailable`): the engine takes a second view only when the
  runner made none before Dart ran, and throws otherwise. An app with windows there has Flutter's engine-only runner (a
  `FlutterEngine` run from `applicationDidFinishLaunching`, no `MainFlutterWindow`, as `tool/desktop_test/app/macos/Runner` and
  Flutter's own windowing example) and calls `run` with `mainWindow`. Such a runner should not end the app when its last window
  closes (`applicationShouldTerminateAfterLastWindowClosed`): a hot restart closes the windows Dart made, and the main window's
  closing ends the app itself.
- On Linux the stock runner serves both: the engine starts when the runner's `FlView` is realized, and with `run(mainWindow:)` that
  view draws no frame, so the runner's window, shown at the first frame, is never shown and the main window is the one Dart made
  (closing it ends the app with exit code 0). No change to the runner is needed. Seen in `tool/desktop_test/check_linux.sh`.
- **On X11, Flutter's engine drawing with OpenGL ended the app as a second window opened** (`BadAccess` from GLX) on each virtual X server
  tried: 5 of 5 starts under Xvnc on x86-64 (Mesa 25.2, software drawing), and under Xwayland in a headless sway. One window ran there,
  and two ran with the engine's software renderer (`FLUTTER_LINUX_RENDERER=software`, with Impeller off in a release runner, as
  `tool/desktop_test/app/linux/runner/my_application.cc` does). Not tried: an X server with a graphics card. On Wayland two windows run.
- `wrap` and `run` also answer every drag of files over the page and over each browser window of the app, with or without a `FileDropArea` there: see "Files and links".
- Closing the main window of a `wrap`ped app is the platform's business; closing any other closes only that window.

### The page's address

```dart
PlatformRouteInformationProvider pageRouteInformationProvider();   // for MaterialApp.router or a RouterConfig; dispose it with the app
// package:caney/testing.dart, not in caney.dart: the same provider over an address a test keeps (null: the route in memory alone)
PlatformRouteInformationProvider addressRouteInformationProvider(PageAddress? address);
abstract interface class PageAddress {
  String get route; Object? get state;                 // the entry shown: its route, `/` for none, and its history.state
  void push(Object? state, String route); void replace(Object? state, String route);
  VoidCallback listen(VoidCallback popped);            // another entry is shown: back, forward, an address typed; returns the stop
}
```

- In a browser page whose windows are views (`caneyStart`) the engine has no implicit view and keeps no address: this provider keeps it
  through the page's URL strategy (hash by default, the app's `usePathUrlStrategy()` or its own; a `<base href>` prefix works with the
  path strategy). Everywhere else (a desktop, a phone, a page of one view) it is Flutter's own `PlatformRouteInformationProvider` at
  `defaultRouteName`, so an app writes no platform test.
- The first route is the address's, `/` for none. A navigation (`navigate`, or a new route) adds one history entry; a replacement
  (`neglect`, or the same route: path, fragment and the query in any order) adds none. Back, forward and an address typed give the app
  the route, and nothing is written in answer.
- The router's `state` is kept as JSON text under `caneyRouteState` in the entry's `history.state` and given back on back, forward and a
  reload. Other members of an object another script keeps there stay; a `history.state` that is not an object is left as it is, and that
  entry keeps no router state.
- A null strategy (the app turned addresses off): nothing is read or written; the routes stay in memory.
- A navigation made in a browser window of the app writes the page's address; the window's own address does not change.
- `dispose` lets go of the `popstate` listener. Nothing of the web reaches a desktop or phone build.
- Not covered: `Navigator.pushNamed` without a `Router`. The engine writes the address only for its implicit view, so in a page of views a
  `Navigator` of named routes changes nothing in the address and the first route is `/`.
- Measured with `tool/browser_test/address.mjs` (the test app's address page; 13 cases) in Chrome 159, Edge 159 and Firefox 162.0,
  headless: a link into the app, navigation, replacement, back, forward, a hash typed, a reload with the router's state beside another
  script's, the path strategy under `/some/prefix/` with a reload, a navigation made in a pop-up, and the page in one view. Back, forward,
  reload and the address typed are the driver's (`Page.navigateToHistoryEntry`, `browsingContext.traverseHistory`); clicks are the
  browser's own pointer input. Not measured: Safari.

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
enum SignInMethodKind { password, certificate, totp, recoveryCode, passkey, proxy }   // .id: 'password', 'certificate', 'totp', 'recovery_code', 'passkey', 'proxy'; static fromId(String) -> kind or null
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
    FutureOr<SignInResult> Function(String? account)? proxy,                            // "continue as who your organisation says": nothing is entered; shown as certificate is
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
  A tab is one semantics node (a tab and a button, its label, `selected`), focusable and focused as the keyboard's focus is.
- A callback that throws shows `strings.failed`. A `PasskeyCancelled` thrown from the passkey callback shows `strings.passkeyCancelled`, not an error.
- Fields carry `AutofillHints` inside one `AutofillGroup`: the account field `accountHints`, the password `password`, a code
  `oneTimeCode`; the account field is asked only in `SignInStep.first`, for password, code and recovery code. The password field has a
  show/hide button (`strings.showPassword`, `hidePassword` as tooltip and semantics label).
- The submit button is off while a field the current method needs is empty (the account where asked, the password or code); it follows
  the controllers, so typing and a password manager's fill both enable it. Nothing says "enter it": the empty case cannot be pressed.
- **In a browser, a password manager fills both fields only on a Flutter with flutter/flutter#190126** (open; an app builds with it from a fork).
  Without it the engine gives the `<input>` of the field that is not focused no size, so a manager that fills only what it can see leaves it
  empty; and a field filled while the window has no focus is emptied as the window gets it back. Measured in Chrome with a manager's events
  replayed, not with a real manager.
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
  `WebAuthnError`); on macOS, AuthenticationServices through caney's macOS plugin (`macos/`, `CaneyPlugin`, channel `caney/passkeys`; `available` is
  true, a build without the plugin throws `UnsupportedError`); on Linux `available` is false, the tab says passkeys are not available
  and the button is off.
  `PasskeyRequest` and `PasskeyAssertion` carry WebAuthn's fields as base64url strings: the app fetches the challenge, builds
  the request, and posts what it chooses of the assertion. The two WebAuthn conversions are `PasskeyRequest.fromJson(Map<String, Object?>)`
  (`PublicKeyCredentialRequestOptionsJSON`, with or without the outer `publicKey`) and `PasskeyAssertion.toJson()`
  (`AuthenticationResponseJSON`, `clientExtensionResults` empty, `userHandle` left out when null). `fromJson` throws a `FormatException`
  naming a member that is invalid or that the class does not carry (a non-empty `extensions`, a member the
  specification does not list); only `hints` and a credential's `transports`, hints to the specification, are ignored. The message names members, never values. A desktop request must name `rpId` (no page host to default to).
  `PasskeyRequest.origin` (default `https://<rpId>`) is the origin Windows' `clientDataJSON` states, the one the server expects; the
  browser and macOS state their own. `timeout` is honoured on the web and Windows (60 s when null there), not on macOS.
  macOS needs the app's Associated Domains entitlement `webcredentials:<rpId>` and the relying party's `apple-app-site-association`
  (macOS 12 or later). The Windows ceremony asks for a user-verification requirement and any passkey for the site; extensions,
  attachment and hybrid transports are not set.
- `SignInStrings` also holds the words of the flow (below) and `copyWith(password:, loading:, refusal:, signingInAs:)`.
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

## Sign-in flow

`package:caney/sign_in.dart` (also in `caney.dart`): `SignInFlow`, the app's half of a sign-in, over a backend the product writes. It draws
`SignInScreen` and the panels around it (loading, cannot reach the server, nothing set up, this app cannot use it) in one look.

```dart
class SignInOffer { const SignInOffer({required List<String> methods, bool next = false, Duration? endsIn, SignInSetup? setup, bool? certificate, String? passwordLabel}); }
enum SignInSetup { allowed, administrator }

abstract class SignInBackend {        // what fails throws; only `offer` must be written, the rest answer SignInDenied('not_offered')
  const SignInBackend();
  Future<SignInOffer?> offer();       // null: somebody is signed in already; throws SignInDenied or SignInHeld when the server refuses one now
  Future<SignInAnswer> password(String account, String password);
  Future<SignInAnswer> code(String code, {required bool recovery});   // no account: it belongs to the sign-in that waits
  Future<SignInAnswer> certificate();
  Future<SignInAnswer> proxy();
  Future<SignInAnswer> passkey(PasskeyAuthenticator authenticator);   // asks its server, then the device, then posts
  Future<void> startAgain();
}
sealed class SignInAnswer;           // SignInDone(), SignInMore(SignInOffer), SignInDenied(String reason), SignInHeld(int seconds, {String? reason})

class SignInFlow extends StatefulWidget {
  const SignInFlow({required SignInBackend backend, required SignInBrand brand, required VoidCallback onSignedIn,
      SignInStrings strings, SignInBackground? background, String Function(String reason, SignInMethodKind? method)? reasonText,
      Map<SignInMethodKind, String> labels, VoidCallback? onSetUp, SignInNotice? notice, PasskeyAuthenticator? passkeys,
      List<String> accountHints, Widget Function(BuildContext, Widget panel)? frame});
}
```

- Reasons are words a program compares: `failed`, `ended`, `not_offered`, `too_many_attempts`, `unavailable`, `no_certificate`,
  `certificate_expired`, `certificate_not_enrolled`, `disabled`; any other word is the app's own and reads `SignInStrings.unknownReason`
  unless `reasonText` says otherwise. `reasonText` is given the method just tried, so "wrong code" and "that passkey was not accepted"
  differ while the server says `failed`; without it `SignInStrings.refusal` has English words for each reason and method.
- A server that answers but offers nothing now (busy, closed for the night) is a `SignInDenied` or `SignInHeld` that `offer()`, or
  `startAgain()`, throws: a panel says the reason's words (`reasonText` is given no method) with the retry button, which for a `SignInHeld`
  comes when its count is over. Anything else thrown shows `unreachable`, and never the error.
- Methods: ids the app does not know are dropped; an offer with none left for that reason shows `notUsable`, an offer with none at all
  `nothingSetUp`. A passkey this device cannot use, and a certificate when `certificate` is false, are left out unless nothing else
  remains, when they are shown and the screen says why. The password tab and field take `passwordLabel`, else `labels`, else
  `strings.password`; the other tabs take `labels`, else `strings`' method words. `proxy` is shown as `certificate` is.
- A later step (`next`) opens at it, the account not asked, under `strings.continuing`; `SignInMore` after a password moves on with the
  account typed. A step with `setup` has a notice: `allowed` with a button calling `onSetUp` (no button when null), `administrator`
  without one.
- `endsIn` counts from the moment the offer arrived (one `Timer`, not restarted by a refused code); when it is up the flow goes back to
  the start with `strings.timeUp`, calling `offer()` and not `startAgain()`. `SignInDenied('ended')` does the same with the reason's words.
  A non-positive `endsIn` is not counted. `SignInDenied('unavailable')` keeps the step and what was typed, but the secret.
  `SignInHeld` counts down as `SignInWait` does. "Start again" on a step calls `startAgain()`, then `offer()`.
- `SignInDone` finishes the autofill context, then calls `onSignedIn`; an `offer()` of null calls `onSignedIn` without finishing it.
  No browser is assumed.
- `frame` wraps every panel, loading and unreachable included. A new `backend` begins again with its offer.
- An answer that comes after the widget is gone, after a new backend, after "start again" or after the step's time is up changes nothing
  (an epoch counter); a second press while a call is out makes no second call. The flow keeps no password, code or token, shows no error's
  text, and logs nothing; the screen under it keeps what is typed in its fields until the step ends.
- Every message panel is a live region (as the screen's notices are) and its retry button takes the focus when it appears. Goldens:
  `flutter test test/sign_in_flow_golden_test.dart --update-goldens`.

## Look

`package:caney/look.dart` (also in `caney.dart`): one set of semantic theme values that a shell, widgets and an app's own theme draw from.

```dart
@immutable
final class LookTokens extends ThemeExtension<LookTokens> {
  const LookTokens({
    required Color bg, surface, raised, border, text, muted, accent, onAccent, success, warning, danger,
    double radius = 12, controlRadius = 8, gap = 16, padding = 12,
    VisualDensity? density,                  // null reads as VisualDensity.adaptivePlatformDensity
  });
  factory LookTokens.fromScheme(ColorScheme scheme);
  static LookTokens of(BuildContext context);   // the theme's own extension, else fromScheme of its colour scheme
  LookTokens copyWith({...}); LookTokens lerp(LookTokens? other, double t); // == and hashCode by value
}
List<String> checkContrast(LookTokens look);    // package:caney/testing.dart, not in caney.dart
```

- `fromScheme`: `bg` is `surface`, `surface` is `surfaceContainerLow`, `raised` is `surfaceContainerHigh`, `border` is `outlineVariant`,
  `text` is `onSurface`, `muted` is `onSurfaceVariant`, `accent` is `primary`, `onAccent` is `onPrimary`, `danger` is `error`. `success` and
  `warning` are a fixed green and amber chosen by the scheme's brightness (`#1B6B2F` and `#8A4F00` on light, `#7FD68F` and `#F2B866` on dark),
  since no scheme role means them and `tertiary` and `secondary` miss 4.5:1 on some seeds.
- No text styles: they stay in the `TextTheme`.
- `checkContrast` gives one line per pair below 4.5:1 (WCAG 2 relative luminance, `contrastRatio`), empty when all pass: `text` and `muted`
  on `bg`, `surface` and `raised`; `onAccent` on `accent`; `success`, `warning` and `danger` as text on `bg` and `surface`. `fromScheme` of a
  light and a dark `ColorScheme.fromSeed` passes for the seeds tested.
- An app or a widget package adds its own `ThemeExtension` built from these (`LookTokens.of(context)`), and never a second set of colours.
- A `ThemeExtension` must come from `package:material_ui/material_ui.dart`, as the `Theme` and `ColorScheme` do: one from
  `package:flutter/material.dart` is a different type that a `material_ui` theme does not hold, so `LookTokens.of` would not find it.

## Shell

`package:caney/shell.dart` (also in `caney.dart`): the pieces a shell is built from, over data and callbacks. Each draws with `material_ui`, takes
its colours from `LookTokens` and `ShellLook`, says every word through `ShellWords`, works from the keyboard and to a screen reader, and has a
visible focus. They import only Flutter, `material_ui` and caney's `look.dart`; the frame also `AppWindows`. There is no preset, no tab strip and no full
screen of the window here.

### Look and words

```dart
final class ShellLook extends ThemeExtension<ShellLook> {
  const ShellLook({required Color rail, bar, selected, onSelected, double iconRailWidth = 56, namedRailWidth = 88, railWidth = 226, barHeight = 56,
      Decoration? selectedDecoration, Color? selectedIcon, EdgeInsetsGeometry railPadding = symmetric(horizontal: 6, vertical: 8),
      double rowHeight = 44, rowGap = 4, TextStyle? sideTitle, sideSubtitle, sideTitleSelected, sideSubtitleSelected});
  factory ShellLook.fromLook(LookTokens look);   // rail and bar: surface; selected: accent at 16% over surface; onSelected: text
  static ShellLook of(BuildContext context);     // the theme's own, else fromLook(LookTokens.of(context))
}
class ShellWords { const ShellWords(); static ShellWords of(BuildContext context); /* English getters and methods */ }
class ShellWordsScope extends InheritedWidget { const ShellWordsScope({required ShellWords words, required Widget child}); }
```

- `selected` with `onSelected` over it reads at 4.5:1 for the seeds tested (light and dark). `ShellLook` has `copyWith`, `lerp` and value equality.
- `selectedDecoration` replaces the flat `selected` behind the rail's selected entry (a border, a gradient, a glow; the ink and the focus ring take its
  corners), and `selectedIcon` colours that entry's icon apart from its label. They are the rail's alone: `SideRow`, the palette and the phone bar keep
  `selected`. A contrast check of `onSelected` over a decoration is the app's.
- `sideTitle` and `sideSubtitle` go over a `SideRow`'s `bodyLarge` in `text` and `bodySmall` in `muted`; while it is selected its colour is `onSelected`, then what
  `sideTitleSelected` and `sideSubtitleSelected` say.
- `rowHeight` is the least height of a rail entry and `rowGap` the room between two; `railPadding` is around what scrolls, and its sides around the
  entries at the foot too. A glow is cut at the edge of the scrolling part, so give it `railPadding` as wide as its blur.
- `ShellWords` is replaced by extending it and overriding what the app words differently, then putting it in a `ShellWordsScope`; widgets read
  `ShellWords.of(context)`, English when there is none. Its words: `sections`, `badge(count)` ("3 new"), `resize`, `resizeHint`, `pixels(count)`,
  `paletteLabel`, `paletteHint`, `paletteNothing`, `paletteSearching`, `paletteFailed`, `paletteResults(count)`, `paletteFirst(shown, count)`, `withKeys(what, keys)`, `dismissNotice`, `noticeKind(kind)`,
  `noticesWaiting(count)`, `copyCommand`, `copied`, `copyRefused`, `selectAll`, `selectRow(name)`,
  `sortedBy(label, ascending:)`.

### Sections and the rail

```dart
class SectionGroup { const SectionGroup({required String id, required String label}); }   // equal by id and label
class AppSection {
  const AppSection({required String id, required String label, String? tooltip, IconData? icon, Widget? symbol, SectionGroup? group,
      bool atFoot = false, bool listed = true, ValueListenable<int>? badge, bool keep = true, required WidgetBuilder main, WidgetBuilder? side,
      double sideMin = 160, double sideMax = double.infinity, ShellPanel? right, bottom});   // an icon or a symbol
}
class SectionRail extends StatefulWidget {
  const SectionRail({required List<AppSection> sections, required String selected, required ValueChanged<String> onSelect,
      bool labelled = false, bool named = false, Widget? head, Widget? foot});
  static Key entryKey(String id);
}
```

- The rail is `ShellLook.iconRailWidth` (56) wide with icons alone, `railWidth` (226) with `labelled`. Icon entries have a tooltip (`AppSection.tooltip`, else the label), labelled ones
  only a `tooltip` given; labelled entries show the label (one line, ellipsis). A heading (`group.label`, upper case, a semantics header) stands where the group changes in the labelled rail; the icon rail has a
  divider there that a screen reader names. Entries with `atFoot` sit below the others, above `foot`. `head` and `foot` are the app's slots.
- `named` (a frame's `railNames`) puts each section's name under its icon in the narrow rail, for sections a person names, which often share an icon: `labelSmall`, two lines at most,
  `ShellLook.namedRailWidth` (88) wide, wider as the person enlarges text. A name that is cut is told whole by a tooltip, on hover and on a held press.
- A section with `listed: false` has no entry in a `ShellFrame`'s rail, phone bar or More: the app shows it by its id (an address, a button of its own), and no entry
  is selected meanwhile. It is never the section shown for want of another while one is listed. (`SectionRail` itself draws every section it is given.)
- The entries above the foot are one scrolling column, built together, between `head` and the foot, which stay in place: fifty sections in a rail 400 high
  scroll and nothing overflows. The rail needs a bounded height. The selected entry is brought into view when
  it changes, by the least scroll that shows it whole; one in view does not move, and the first entry shows its heading too.
- `badge` draws a count (`99+` above 99, nothing for 0) after the label, or on the icon's top end; the entry's semantics label adds `ShellWords.badge(count)`.
- Keys: Up and Down move between entries, Home and End go to the first and last, Enter and Space choose. Tab stops only on the selected entry (the first
  when none is). A focused entry has a 2 px ring in `LookTokens.accent` while the person uses a keyboard. Each entry is one semantics node: a button
  with `selected`, its label (and the badge's words) read once, a tap, and focusable and focused as the keyboard's focus is, so a screen reader follows
  the arrow keys (in a browser the entry's element takes the page's focus). The phone bar's entries and the sign-in screen's method tabs are the same.
- Right to left mirrors the rail: the icon is at the start, the badge at the end.

### Kept alive

`KeptAlive({required bool shown, required Widget child})`: the child is built when first shown, then kept built and laid out at the full size
while `shown` is false: not painted, `TickerMode` off, no pointer, no focus (an `ExcludeFocus`), not read out, and never an `Offstage`, so a surface sized
from its constraints keeps its size. `KeptAlive.shownOf(context)` says whether the widget is in front (no `KeptAlive` above hides it).

### Splits and the side pane

```dart
class ResizeDivider extends StatefulWidget {
  const ResizeDivider({Axis axis = Axis.horizontal, String? label, String? value, String? increasedValue, decreasedValue, bool growsTowardEnd = true,
      double step = 16, required ValueChanged<double> onDelta, required VoidCallback onEnd, required VoidCallback onReset});
}
enum SplitPart { first, second }
class SplitPane extends StatefulWidget {
  const SplitPane({required Widget first, second, Axis axis = Axis.horizontal, SplitPart sized = SplitPart.first, required double size,
      double? defaultSize, double minSize = 120, double maxSize = double.infinity, double otherMin = 120,
      ValueChanged<double>? onChanged, ValueChanged<double>? onEnd, VoidCallback? onReset, String? label, double step = 16, Key? dividerKey});
}
class SidePane extends StatelessWidget { const SidePane({required String title, required Widget body, Widget? trailing, List<Widget> aboveDivider = const [], Widget? footer, EdgeInsetsGeometry titlePadding}); }
class SideRow extends StatelessWidget { const SideRow({Widget? leading, String? title, Widget? titleWidget, String? subtitle, bool selected = false, required VoidCallback onTap, List<Widget> trailing = const []}); }
```

- `axis` is the axis the panes lie along: `Axis.horizontal` is a vertical bar between panes side by side. The bar is 9 logical pixels thick with a 1 px line
  (3 px, accent, while hovered, focused or dragged) and at its middle a mark of 4 by 32 px in the scheme's `outline` that says it moves. In a `SplitPane`, the
  frame's included, a finger or a pen may take hold of it over 24 px, 7.5 of each pane: a drag along the axis alone; taps, scrolls the other way and a mouse
  there are the pane's. A `ResizeDivider` an app places by itself has its 9 px. `ResizeDivider` reports the distance asked, positive toward the end of the axis (left in right-to-left
  text), and leaves limits to its owner: a drag reports each move and then `onEnd` once; an arrow key moves `step` (Shift: four times that) and calls `onEnd`; Home and a
  double click call `onReset`. Up and Down are for `Axis.vertical`, Left and Right for `Axis.horizontal` (reversed in right-to-left text). It takes the focus on a
  press, a drag start and a double click. It is a slider to a screen reader, with `label` (`ShellWords.resize`), `value`, `ShellWords.resizeHint`, and increase and decrease actions,
  which make the size larger and smaller whichever side of the bar the sized pane is on (`growsTowardEnd`).
- `SplitPane` has one pane, `sized`, whose `size` the person changes; the other takes the rest. `size` is the start and what the app gives afterwards (a new
  value replaces the held one). The size stays within `minSize`, `maxSize` and what `otherMin` leaves; when the room is smaller than both minimums the
  sized pane gives way first, then the other, so nothing overflows. `onChanged` is told every step, `onEnd` at the end of a drag, a key press or a reset, with the
  size held. Home and a double click return to `defaultSize` (the first `size` when null), told to `onReset` where it is given in place of the other two: the
  frame's dividers forget the size in the layout then. Its divider's value is `ShellWords.pixels(size)`. A `SplitPane` may
  hold others and needs a bounded extent along `axis`.
- `SidePane` is a title (a semantics header, two lines at most), a `trailing` control, `aboveDivider` widgets, a divider, `body` filling the rest, and a `footer`, on
  `ShellLook.rail`. `SideRow` is a button with `selected` on `ShellLook.selected`, an icon or picture, a title and a second line, each one line with ellipsis.

### Breakpoints

```dart
enum ShellForm { phone, drawer, iconRail, labelledRail }
class ShellBreakpoints {
  const ShellBreakpoints({double phone = 600, double compact = 900, double wide = 1200,
      double short = 480, double? panelBeside, panelSheet});   // assert: 0 <= phone <= compact <= wide
  PanelPlacement placementFor(double width);   ShellForm formFor(double width, [double height = double.infinity]);   ShellForm of(BuildContext context);
}
```

- Below `phone`: `phone`; below `compact`: `drawer`; below `wide`: `iconRail`; from `wide`: `labelledRail`. Neighbouring numbers may be equal and that step is
  never answered: 600, 600, 840 gives no drawer, `compact` equal to `wide` no icon rail, a `phone` of 0 no phone bar, a `wide` of
  `double.infinity` icons alone at every width. Numbers that decrease are an assertion.
- A window lower than `short` (a phone on its side) has the narrow rail where its width would give the labelled one; 0 for never, and nothing changes where `compact` equals
  `wide`. It is the window's height (`MediaQuery`'s size), so a keyboard that opens changes nothing.
- `placementFor`: a panel nobody pinned lies beside the main view from `panelBeside` (`wide` when null), is a sheet from `panelSheet` (`compact` when null, never above
  `panelBeside`), and full screen below.

### Layout that is remembered

```dart
abstract interface class LayoutStore { Future<String?> read(); Future<void> write(String text); }
abstract interface class SyncLayoutStore implements LayoutStore { String? readNow(); }   // read as the ShellLayout is made
final class MemoryLayoutStore implements LayoutStore { String? kept; }
SyncLayoutStore browserLayoutStore(String key);   // package:caney/web.dart: the page's localStorage; UnsupportedError off the web
enum PanelSlot { right, bottom }
enum PanelPlacement { hidden, side, sheet, fullScreen, window }
class ShellLayout extends ChangeNotifier {
  ShellLayout({LayoutStore? store, void Function(Object error, StackTrace stack)? onError});
  Future<void> load();   Future<void> flush();   void reset();
  String? get section;   void select(String id);   void knowSections(List<String> ids, {bool complete = false});
  double? sideWidth(String id);   void setSideWidth(String id, double? width, {bool keep = false});
  double? paneSize(String id);  void setPaneSize(String id, double? size, {bool keep = false});   // a ListDetail's
  bool? get railLabelled;  void setRailLabelled(bool? labelled);   // null: the width decides
  bool sideCollapsed(String id);  void setSideCollapsed(String id, bool collapsed);  void toggleSide(String id);
  String? item(String id);        void setItem(String id, String? item);
  double scroll(String id);       void setScroll(String id, double offset, {bool keep = false});
  bool panelOpen(PanelSlot slot); void setPanelOpen(PanelSlot slot, bool open);      void togglePanel(PanelSlot slot);
  double? panelSize(PanelSlot slot);  void setPanelSize(PanelSlot slot, double? size, {bool keep = false});
  PanelPlacement? panelPlacement(PanelSlot slot);   void setPanelPlacement(PanelSlot slot, PanelPlacement? placement);   // null: the width decides
}
```

- One JSON text, whose form is caney's own. The app says where it lives (`LayoutStore`: a file, browser storage); `MemoryLayoutStore` keeps it for the run.
- A choice (`select`, collapse, item, open, placement, a value cleared with null) is written at once. A change made while dragging (`keep` false) notifies and is
  held; `keep: true` at the end of the drag writes it, so a drag is written once, never per frame. `setScroll` never notifies and goes with the next write or `flush`.
  A width, size or scroll that is not finite or is negative is ignored. A call that changes nothing neither notifies nor writes.
- Writes run one at a time, in order, each carrying the latest state; changes made during a write are coalesced into the next one. `flush` writes what is held and
  completes when the writes are done. Nothing is written before the text has been read: the first write reads it when nobody called `load`. A value set, or
  cleared, before that is the person's and wins over the one in the text, and the rest of the text stands. A complete list of sections given meanwhile decides once it has been read.
- A text that is not a layout is ignored, value by value: invalid JSON, another type, or a field of the wrong type leave the default for that field.
- **The first frame.** With a `SyncLayoutStore` the layout is what was kept as soon as it is made, and `load` has nothing to do; a `readNow` that throws is told to `onError` and the defaults
  stand. With any other store the first frame has the defaults until `load` has read. `browserLayoutStore` throws nothing: where the browser refuses its storage the layout is kept while
  the page is open. Each tab writes the whole text, so the last to change it is remembered.
- `reset` puts the arrangement back: the rail by the width, side panes shown at their own widths, panels closed, at their own sizes, placed by the width. The section, items and scrolls stay.
- A store that throws is told to `onError` (read or write) and never thrown into a frame; the next change writes again.
- Sections may be unknown when the text is read (a server's list arrives after the first frame). `section` is the remembered one while no list was given or while it is in the
  list; otherwise the first of the list, **without** replacing what is remembered, until `knowSections(ids, complete: true)`: then a remembered section that is not in the list is replaced by
  the first and written. `select` is always remembered.

### A list and its detail

```dart
class ListDetail extends StatefulWidget {
  const ListDetail({required Widget list, required Widget? detail, required VoidCallback onClose, Widget? empty,
      SplitPart sized = SplitPart.second, double size = 480, listMin = 360, detailMin = 360, maxSize = double.infinity,
      ShellLayout? layout, String? id, ValueChanged<double>? onResized, String? label, detailLabel});
  static bool isBeside(BuildContext context);   // false in a detail that is a page: draw a button that goes back
}
```

- Beside each other where its own room has `listMin` and `detailMin`, else one at a time, the detail over the list as a page. With nothing chosen (`detail` null) `empty` is beside the list, or the
  list has all the room. The app holds what is chosen; `onClose` asks it to give null. Nothing is added to a browser's history.
- The list keeps its `State` and its scroll under a page. The detail keeps its `State` between the two forms by its key: give each choice a key, or two share one `State`. Into a window or full
  screen it goes along only if the app moves it there; while it is out give `detail: null`.
- `sized` is the pane with the size (`first` the list, `second` the detail), the other takes the rest. `onResized` tells the size once, at the end of a drag; the panes themselves are laid out at
  each step. With `layout` and `id` it is remembered (`ShellLayout.paneSize`), else kept while the widget is.
- As a page: back and Escape call `onClose`, Escape only when nothing in the detail took it (a terminal keeps it). The focus goes to the detail and returns to where it was in the list; beside
  each other it stays where it is. A screen reader hears `detailLabel` and not the list. In a section that is hidden, back is not its.

### Dialogs

```dart
Future<T?> showShellDialog<T>(BuildContext context, {required WidgetBuilder builder, double maxWidth = 560, double sheetBelow = 600,
    bool Function(ShellDismissal cause)? dismissible, String? label});
enum ShellDismissal { outside, escape, back, drag }
class ShellDialog extends StatelessWidget {
  const ShellDialog({required String title, required Widget body, Widget? leading, List<Widget> actions = const [], bool scrolls = true});
}
```

- In the middle of the window; a sheet along the bottom of one narrower than `sheetBelow`. It changes between the two with the window, and its content keeps its `State`. The keyboard
  of a phone pushes it up. Close it with `Navigator.of(context).pop(answer)` from inside, which `dismissible` is not asked about.
- `dismissible` is asked with what caused the dismissal: a press on the ground, Escape (only when nothing in the dialog took it), back, or the sheet pulled down (its handle pressed too). False
  leaves it open: to ask "Discard?" first, show another dialog from there, answer false, and pop this one when the answer comes.
- It opens in the window of `context`: a panel out in a window has a `Navigator` of its own there, so `showDialog` and menus open there too.
- `ShellDialog` keeps its title and actions in view and scrolls the body; `scrolls: false` for a body that scrolls itself. The main action is the last of `actions`; where they do not fit beside
  each other they are on lines of their own, the main one first. In a very low window the title and the actions scroll each in its own part, so nothing overflows.
- To follow something that changes while it is open, put a `ListenableBuilder` around the `ShellDialog` in `builder`; a field in the body keeps its text.
- A screen reader hears it as a dialog by its title (`label` for content of the app's own); the ground and the handle are `ShellWords.closeDialog`.

### A choice out of a few, and a command to copy

```dart
class SegmentOption<T> { const SegmentOption({required T value, required String label, IconData? icon, String? tooltip, bool enabled = true}); }
class SegmentedChoice<T> extends StatelessWidget {
  const SegmentedChoice({required String label, required List<SegmentOption<T>> options, required T? selected,
      required ValueChanged<T>? onChanged, bool compact = false});   // label: what is chosen, for a screen reader; onChanged null: off
}
class CommandLine extends StatefulWidget { const CommandLine(String command, {TextStyle? style}); }   // style over bodyMedium in 'monospace'
```

- `SegmentedChoice` has its options beside each other where all their labels fit whole in the width its parent allows, at the person's text size; else it is a button with the chosen
  label and a menu of the same options. Where the width has no limit (in a `Row`, not `Expanded`) it is always segments. It has no intrinsic size: in an `IntrinsicWidth` give it a width.
- `onChanged` is not told the value already chosen. A `selected` that no option has, or null, leaves none chosen, and the menu's button then says `label`. An option that is not `enabled`
  keeps its place; its `tooltip` can say why. `compact` is lower, for a row of tools. The chosen one is on `ShellLook.selected`, in bold.
- `CommandLine` is in `package:caney/command_line.dart` (also in `caney.dart`), not in `shell.dart`: it needs `copyText`, and the shell alone brings no file or link plug-in. It shows the command whole (it wraps, left to right in every language), selectable, with a button that copies it by `copyText`: a check mark and "Copied" for 2 seconds, or
  under the line `ShellWords.copyRefused`, which stays until a press that copies. It needs no `ShellNotices`. The `monospace` family is the platform's; in a browser give a font of the app's own
  in `style`.

### A table of rows

```dart
typedef ItemSort = ({String column, bool ascending});
class ItemColumn<T> {
  const ItemColumn({required String id, required String label, required Widget? Function(BuildContext context, T row) cell,
      double? width, int flex = 1, double minWidth = 80, bool sortable = false, bool atEnd = false, bool actions = false, int? leaves});
}
class ItemTable<T> extends StatefulWidget {
  const ItemTable({required List<T> rows, required String Function(T row) rowId, required List<ItemColumn<T>> columns, String Function(T row)? rowName,
      ItemSort? sort, ValueChanged<String>? onSort, ValueChanged<T>? onOpen, onOpenAside, Set<String>? selected, ValueChanged<Set<String>>? onSelected,
      Widget? Function(BuildContext context, T row)? below, Widget Function(BuildContext context, T row)? card, Widget? empty,
      double cardsBelow = 600, double minRowHeight = 44, EdgeInsets padding = symmetric(horizontal: 12), bool scrolls = true});
}
```

- The app sorts, narrows and holds what is selected; the table draws `rows` as given. It keeps no row it built: each build asks the cells in view again, so a cell may
  read something beside its row. `rowId` is unique (an assertion) and stays with its row.
- **Columns.** One with `width` has it; the others share the rest by `flex`, none below `minWidth`. Where they do not all fit, those with `leaves` go, the lowest number first; then all
  give way alike. A cell may be null, may wrap (its row grows) and may hold controls. A header is two lines at most. `onSort` is told the id of a `sortable` column pressed;
  which way it sorts then is the app's, and `sort` draws the arrow.
- **Cards.** Below `cardsBelow` of the table's own width a row is a card: the first column's cell, then each other's label and cell, a null cell with no label, and the cells of `actions` columns
  at its end. `card` draws the content in place of the labelled cells. 0 keeps columns at every width, better for numbers that are read down. Cards have no header, so the sort needs
  a control of the app's there.
- **Keys.** The rows are one Tab stop, and Tab goes from there to the controls in the cells of the row the keyboard is at, then out of the table; a row's checkbox is no stop,
  since Space does the same. Tab into rows that were scrolled is at the first in view, or brings the keyboard's row back. Up, Down (K, J), Page Up, Page Down, Home and End move a place that is a row's id: it goes with its row when the order changes or a row comes, passes to
  the row in its place when it is gone, and its row is scrolled into view, however far: going far builds the rows there and none between (10,000 rows in a test). A scroll bar pulled far
  does build those it passes, as any list of rows of their own heights. Enter opens, Space selects. A key pressed in a control of a cell is that control's.
- **Presses.** `onOpen`, or with none a press selects. `onOpenAside` is told of the middle button and of a press with Ctrl or Cmd, inside the click, so `openLink` may open a tab there; it is not a link,
  and has no link's menu. With neither `onOpen` nor `selected` the rows take no focus.
- **Selecting.** `selected` with `onSelected` puts a checkbox before each row and one for all shown, in three states. That one adds or takes away the rows given; ids that are not among them stay.
- `below` is unfolded under its row, outside of what is pressed. `scrolls: false` builds all rows in the height they need, for a short table in a page that scrolls; otherwise the table
  needs a bounded height and builds what is in view.
- A screen reader hears each cell after its column's label, the row by `rowName` with whether it is selected, and the page's focus is on the row the keyboard is at. The table roles are
  not used: Flutter allows none with a scrolling list between a table and its rows.
- Measured with `tool/browser_test/item_table.mjs` (the test app opened with `?table`; 6 cases, a `SegmentedChoice` and a `CommandLine` in the same page) in Chrome 159, Edge 159
  and Firefox 162, headless: the middle button opens the tab from the click, the keyboard's row is in view, and with semantics on `document.activeElement` is that row's element. Not measured:
  Safari, a touch screen, a person's screen reader.

### Command palette and shortcuts

```dart
class CommandItem {
  const CommandItem({String? id, required String label, String? detail, IconData? icon, Widget? symbol, List<String> keywords = const [],
      String? group, required VoidCallback run});   // symbol: drawn in place of icon; keywords: matched, never shown
}
typedef CommandSource = FutureOr<List<CommandItem>> Function(String query);
class CommandPalette extends StatefulWidget {
  const CommandPalette({List<CommandItem>? items, CommandSource? source, Listenable? refresh, VoidCallback? onClose, int limit = 100});   // items or source
  static Key rowKey(int index);
}
Future<void> showCommandPalette(BuildContext context, {List<CommandItem>? items, CommandSource? source, Listenable? refresh, int limit = 100});

SingleActivator chord(LogicalKeyboardKey key, {bool shift = false, bool alt = false});   // Cmd on macOS, Ctrl elsewhere
class ShortcutSpec { const ShortcutSpec({required String id, required String what, required String keys, bool reserved = false});
                     const ShortcutSpec.note({required String id, required String what, required String shown}); }
class ShortcutTable {
  ShortcutTable(Iterable<ShortcutSpec> specs, {Map<String, String> overrides = const {}});
  List<ShortcutSpec> get specs;  List<String> get rejected;
  SingleActivator? activator(String id);  String? keys(String id);  List<({String keys, String what})> get help;
  Map<ShortcutActivator, VoidCallback> bindings(Map<String, VoidCallback> actions, {bool Function(BuildContext focused)? leaveTo});
  BoundShortcuts bind(Map<String, VoidCallback> actions, {bool Function(BuildContext focused)? leaveTo});
  static SingleActivator? parse(String text);   static String shown(String text);   // chord text as keys() writes it here
}
final class BoundShortcuts { Map<ShortcutActivator, VoidCallback> get bindings;  ShortcutSpec? specOf(KeyEvent event); }
```

- The palette's field takes the focus. Every word typed must be in a label, detail or keyword (any case); a label equal to the text comes first, then labels that begin with it, the rest in the
  given order. Up and Down choose (wrapping), the chosen row is brought into view and is `selected` to a screen reader; Enter (or the keyboard's done) runs it; Escape calls `onClose`. While an input method composes a word these keys are its own. A
  choice calls `onClose` first, then `run`. A `source` is asked for the empty query when the palette opens and for each query after; it may answer at once or later, and the palette shows
  "searching" (no rows, Enter does nothing) until it answers; an answer to a query that is no longer the latest is dropped, and one that fails shows `ShellWords.paletteFailed`. A line under the
  field is a live region with the count (`ShellWords.paletteFirst`, "First 20 of 143 results", when more match than `limit`, which cuts the best ones before
  they are grouped), "nothing matches", "searching" or the failure. `showCommandPalette` shows it in a dialog near the top, closed by Escape, a click outside or a choice.
- `group` is a heading over its rows (a semantics header): rows with none come first, then each group in the order its first row comes. Up and Down pass over
  headings, and a filter that empties a group leaves its heading out.
- When `refresh` tells, the items are filtered again, or the source asked again, for the text as typed. The row chosen when they come stays chosen while it is still there (by
  `id`, else by label and group), else the first is; the rows stay on screen while the source is asked again, with no "searching" between.
- Chord text is modifiers and a key joined by `+`: modifiers `Ctrl`/`Control`, `Cmd`/`Command`/`Meta`/`⌘`, `Shift`/`⇧`, `Alt`/`Option`, and `Mod` (Cmd on macOS, Ctrl elsewhere); keys are
  letters, digits, `, . / ` = -`, `Esc`, `Tab`, `Space`, `Enter`, `Backspace`, `Delete`, `Home`, `End`, `PageUp`, `PageDown`, `Up`, `Down`, `Left`, `Right`, `F1`..`F12`, in any case.
  `parse` is null for anything else. A default that is not a chord, or two specs with one id, is an assertion.
- `overrides` map an id to chord text; a blank one is the default. One that is not a chord, names no spec or names a note is skipped, its id is in `rejected`, and the default stays. `keys` shows
  a default with `Mod` written as `Ctrl`, and an override as the person wrote it; on a Mac both in Apple's symbols and order (`⌃⌥⇧⌘` before the key: `⌃⌘I`), a chord
  inside a note's text too. A `note` is a line for the help sheet with no binding.
- `bindings` is for a `CallbackShortcuts`: only the specs that have an action. Two specs with the same keys are bound once, to the later. A shortcut with no Ctrl, Cmd or Alt
  (`J`, `?`, `Enter`, `Tab`, an arrow) does not fire while a text field has the focus, so typing and editing are not taken; chords, `Esc` and function keys fire there. A chord with Ctrl and Alt does not
  fire for a character typed with AltGr, which Windows reports as those two. `leaveTo` is told the
  context of the widget that has the focus; when it answers true, no shortcut of the table fires and the key goes on to that widget (a terminal that takes `Ctrl+K`),
  but one marked `reserved`, which fires all the same.
- **A widget that takes every key** (a view of another computer) keeps the shell's shortcuts above it from firing, since a key it handles goes no further. `bind` gives the same
  bindings as an object to ask: in its key handler the widget answers `ignored` when `specOf(event)` is not null, and takes the key otherwise.

  ```dart
  late final shortcuts = table.bind(actions, leaveTo: (focused) => remote.hasFocus);   // kept as long as the bindings are
  // above: CallbackShortcuts(bindings: shortcuts.bindings, child: ...)
  KeyEventResult onKey(FocusNode node, KeyEvent event) {
    if (shortcuts.specOf(event) != null) return KeyEventResult.ignored;                // the shell's, its key-up too
    send(event);
    return KeyEventResult.handled;
  }
  ```

  `specOf` decides at the key-down by the rules of `bindings`, and gives the same answer for that key's repeats and its key-up, whatever the modifiers did since: with Ctrl let go
  before F11, the widget does not see an F11 come up that it never saw go down. Every key event has to be asked about. Only a chord's last key is kept: its modifiers went to the
  widget as they were pressed, and their key-ups follow, so the other side sees `Ctrl+Shift` go down and up with nothing between. What else such a widget does is its own: send
  with a key-up what its key-down sent (the character has changed when Shift is up first), let everything go when the focus or the window's focus leaves (Flutter's focus stays
  where it is when a person switches to another program, and no key-up comes), and drop the key-up of a key it no longer holds.

### Notices

```dart
enum NoticeKind { info, success, warning, error }
class NoticeAction { const NoticeAction({required String label, required VoidCallback onPressed}); }
class ShellNotices extends ChangeNotifier {
  ShellNotices({Map<NoticeKind, Duration?> durations = defaultDurations, Duration actionDuration = const Duration(seconds: 10)});
  static const Map<NoticeKind, Duration?> defaultDurations;   // 5 s for info, success and warning; error: null, it stays
  static ShellNotices of(BuildContext context);   static ShellNotices? maybeOf(BuildContext context);   // the queue of the context's window
  Duration? durationOf(ShellNotice notice);
  static const Duration stays;                                // a duration: until it is dismissed
  void show(String text, {NoticeKind kind = NoticeKind.info, NoticeAction? action, Duration? duration});   void dismiss();
  ShellNotice? get current;  int get waiting;  bool held;   // set by NoticeView
}
class ShellNoticesScope extends InheritedWidget { const ShellNoticesScope({required ShellNotices notices, required Widget child}); }
class NoticeView extends StatefulWidget { const NoticeView({required ShellNotices notices}); }
```

- One queue, one notice at a time, in order. A notice stays as long as `durations` gives its kind, and at least `actionDuration` with an action; a kind given null,
  or left out, stays until it is dismissed (an error, by default). `show(duration:)` gives one notice its own time, `ShellNotices.stays` none. The next notice waits behind one that stays, and the card shows how many wait
  (`ShellWords.noticesWaiting`), so nothing is lost and nothing is drawn twice. While the pointer or the focus is on a notice (`held`) it does not time out, and the
  full time starts again when it is let go. The same notice (text, kind, action label) shown again right behind itself is not queued twice. An action runs and then dismisses its notice; the close
  button dismisses. `NoticeView` draws the current notice as a card at most 480 wide on `LookTokens.raised`, its icon in the kind's colour (`accent`, `success`, `warning`, `danger`); the text is a live
  region whose label is `ShellWords.noticeKind(kind)` and the text. The frame places it; it draws nothing when there is no notice.
- A window shows its own notices: `ShellNotices.of(context)` finds the queue of the `ShellNoticesScope` above, which the frame gives its window and each window a
  panel goes out to, each with its `NoticeView`, so a notice is shown and read out once, where the person is. Two `NoticeView`s over one queue at the end of a
  frame are an assertion. A panel's window keeps the frame's `durations` and `actionDuration`.
- While a page, a dialog or a menu of the app's navigator covers the frame, or a sheet, a full-screen panel or the drawer of its own is open, its notice is drawn in the root overlay above it, at the same place of the
  window, and can be pressed there.

### Frame and panels

```dart
class ShellFrame extends StatefulWidget {
  const ShellFrame({required List<AppSection> sections, required ShellLayout layout, ShellBreakpoints breakpoints = const ShellBreakpoints(),
      String? section, ValueChanged<String>? onSection,   // given together, or neither
      Widget? topBar, Set<ShellForm> topBarOver = const {}, List<Widget> strips = const [], Widget? railHead, railFoot,
      ShellPanel? right, bottom, Widget? dock, statusBar, ShellNotices? notices, Widget? over,
      ShellFrameController? controller, Widget Function(BuildContext context, Widget child)? wrapWindow,
      int phoneBarCount = 4, double sideWidth = 280, double dividerStep = 16, bool drawerIcons = false, bool railNames = false});
  static ShellFrameControl of(BuildContext context);   static Rect areaOf(BuildContext context);
  static const Key sideDividerKey;   static Key panelDividerKey(PanelSlot slot);   // for tests: the frame's ResizeDividers
  static const Key phoneBarKey;                                                       // for tests: the bar shown on a phone
}
class ShellFrameController { ShellFrameControl? get frame; }       // for what is above the frame; null while none is built
abstract interface class ShellFrameControl {
  ShellForm get form;   bool get canFoldRail;   void toggleRail();   // labels or the narrow rail, remembered
  String? get section;   void select(String id);
  bool get hasNavigation;   void openNavigation();                 // the drawer
  PanelFocus get focus;   void setFocus(PanelFocus focus);
  PanelPlacement? placement(PanelSlot slot);   PanelPlacement? pinned(PanelSlot slot);
  bool get canOpenWindows;   bool canOpenWindow(PanelSlot slot);   void openWindow(PanelSlot slot);   void place(PanelSlot slot, PanelPlacement? placement);   void closePanel(PanelSlot slot);
}
enum PanelFocus { none, main, right, bottom }
class ShellPanel {
  const ShellPanel({required String title, required WidgetBuilder body, double size = 360, minSize = 200, maxSize = double.infinity,
      double maxShare = 1, bool keep = true, bool atStart = false, bool underMain = false, Widget Function(BuildContext context, Widget controls)? header,
      bool windowed = true, String? windowTitle, Size windowSize = const Size(480, 640)});   // size: a right panel's width, a bottom one's height
}
enum LayoutButton { window, place, fill, close }
class LayoutControls extends StatelessWidget {
  const LayoutControls({required PanelSlot slot, Set<LayoutButton> buttons = all, Map<LayoutButton, String> shortcuts = const {}});
}
```

- **Form.** `breakpoints` decide: the labelled rail from `wide`, the icon rail from `compact`, a drawer below it (the labelled rail and, under it, the
  section's side pane), and below `phone` a phone bar. The section's `main` is in a `KeptAlive`, or is disposed when another
  is chosen where `AppSection.keep` is false; its `side` lies beside it in a `SplitPane` with a divider
  (`ShellWords.resizeSide`; width by section, `ShellLayout.sideWidth`, collapsed by `sideCollapsed`). The drawer is opened by the app's top bar through
  `ShellFrame.of(context).openNavigation()` when `hasNavigation` (and by the edge swipe). On a phone the side pane is in the drawer, so it stays one
  gesture away and the main view keeps the width. Fewer than two sections: no rail and no phone bar, unless the rail has `railHead` or `railFoot`.
  `toggleRail()` folds the rail or unfolds it, for a button the app draws (in `railHead`, say): `ShellLayout.railLabelled` wins over the width wherever there is a rail, and `form` says
  what is drawn. A window lower than `ShellBreakpoints.short` keeps the narrow rail (`canFoldRail` false there), and the choice comes back with the height.
  `drawerIcons`: where the section has a side pane, the drawer holds the icon rail beside it, and the pane has the whole height.
- **Phone bar.** The first `phoneBarCount` sections (those `atFoot` last) and More, which opens the rest in a sheet as a labelled rail, with groups,
  at-foot entries, `railHead` and `railFoot`; More has the sum of the `badge`s of the sections it opens; More is selected while the section shown is not in the bar. When the sections fit with one more and the rail
  has no head or foot, there is no More: it would take that section's room. A test finds the bar by `ShellFrame.phoneBarKey`, an entry by its
  words inside it, and reads the one shown from the semantics: `expect(tester.getSemantics(entry), isSemantics(isSelected: true))`.
- **Routes and the dock.** The sections' part has a `Navigator` of the frame's own: `Navigator.of(context).push` from a section covers that part only,
  under the bars, the rail, the panels and the dock, and choosing a section takes those routes away; a route on the app's root navigator
  (`rootNavigator: true`, a dialog) covers the whole window. `dock` lies along the bottom, above the status bar, and above the phone bar on a phone; it
  keeps its `State` through a change of section, width, form or `topBarOver`, and stays usable while a route is pushed in the frame. Null takes no room.
- **Bars and safe areas.** `topBar` across the top, `strips` full width under it, `statusBar` at the very bottom (above the phone bar). Each safe area is
  counted once in every form: the top by the top bar, or the first strip, or the sections when there is neither; the bottom by the last bar. With
  `topBarOver` containing the form, the bar lies over the sections, which draw from the top with its height added to their `MediaQuery` top padding.
  The notices (`notices`, or a queue of the frame's own; `ShellNotices.of` finds it) are drawn above the dock, the status bar and the phone bar, and above a
  bottom panel that lies under the main view. A drawer that has nothing to hold any more closes.
- **Panels.** `right` and `bottom` are open as `ShellLayout.panelOpen` says. Placement is `ShellLayout.panelPlacement` when the person pinned one,
  else by width (`ShellBreakpoints.placementFor`): `side` (beside the main view, sized by a divider within `minSize`, `maxSize` and `maxShare` of the frame, and
  remembered by `panelSize`), `sheet` (over the frame on a scrim; Escape or the scrim closes it), `fullScreen`. The body keeps its `State` between those and through a change of width. Under a sheet the
  frame takes no focus; under a full-screen panel it is not drawn either. Each panel's header holds its `LayoutControls`: out to a window (where
  `AppWindows` has them), a menu of placements (`ShellWords.panelPlacement`), take the work area and give it back (beside the main view or a sheet), and close.
  `ShellPanel.header` draws the bar instead, given those buttons (in a window, the one that brings the panel back): the app's tabs, for one. A bar with no room
  for all of them (40 pixels each) draws its own `LayoutControls` with some `buttons`; `shortcuts` puts the keys the app bound in a button's tooltip
  (`ShellWords.withKeys`). `windowed: false` keeps a panel from going out to a window: no button, and `openWindow` does nothing.
- **Kept panels.** A panel's body is built when first shown and stays built, at the size it would be shown at (the frame's on a phone), while the panel is closed or another section is shown: not painted, its
  tickers off, `KeptAlive.shownOf` false. `ShellPanel.keep: false` disposes it.
- **A section's own panels.** `AppSection.right` and `bottom` are shown in place of the frame's while the section is, each with a body of its own; whether a slot is
  open, its size and its placement are one for every section. One out in a window stays there while other sections are shown. They go with a section whose `keep` is false.
- **Under the main view.** `ShellPanel.underMain` puts a bottom panel under the main view alone, with the section's side pane at its full height beside both.
- **At the start.** `ShellPanel.atStart` puts the right panel between the rail and the section (its sheet at the start edge), taking room from it as at the end; its
  body keeps its `State` when the app changes this.
- **`PanelFocus`.** `setFocus(right)` gives the right panel the whole work area (rail and bars stay), `main` the main view, `bottom` the bottom panel;
  `none` gives back each size to the pixel. The panel's bar and body keep their `State`, and what had the focus in it has it still, as when a
  panel goes from beside to a sheet. It is not remembered: opening or closing a panel ends it, so a
  shortcut that opens one while the main view is alone shows it. A panel takes it while it is beside the main
  view or a sheet over it; asked of any other, `setFocus` does nothing.
- **A window.** `openWindow` calls `AppWindows.open` in the click itself (`windowTitle`, `windowSize`); when that answers null the panel is shown
  where it would be without a window (its pin stays) and a notice says `ShellWords.windowRefused(lastRefusal)`, with `tryAgain` where the browser blocked it. An app that opens
  windows of its own may say the same words.
  While it is out the frame gives its room back; the window has the app's theme, localizations, words and direction, an `Overlay` of its own, a `Navigator` for its dialogs and menus, under it what `wrapWindow` puts around the panel
  (the app's own inherited widgets, read from the frame's context and asked again when they change), its own `ShellNoticesScope` and `NoticeView`, and a
  button (`ShellWords.panelBack`) that closes it. Closing the window brings the panel back as it was placed before; closing the panel, or an app that
  no longer gives it, closes the window.
  The body goes out and comes back with its `State` (its scroll, what was typed, the focus as the window gives it): it is one widget moved between two views
  of the app. A field of it loses the focus first and is moved one frame later, since its handles and menu belong to the old view; in a browser the autofill forms of
  the page are forgotten then too (`TextInput.finishAutofillContext`), as the engine would give the field back the one in the old window's page. A body that
  holds a platform view keeps it (the engine appends its nodes to the other view's host as it draws): a `PictureSurface` there is
  measured in `tool/browser_test/playback.mjs` (below, "Playback"); another platform view was not tried. A panel remembered as `window` opens none at start (a
  browser opens one only in a click): it is shown as the width decides, with the button that sends it out, and the remembered choice stays until the
  person makes another.
- **`over`.** Drawn over all the frame draws, under its sheets and drawer, taking only the pointers its own children take: a panel that floats or docks on
  the left is the app's, there. `ShellFrame.areaOf(context)` is the work area (beside the rail, between the bars) in its coordinates.
- **What is built again.** A widget that calls `ShellFrame.of` is built again when something `ShellFrameControl` answers has changed, and not at each build of the frame. A step of a
  divider's drag builds nothing of the sections, the panels or the bars, and its end builds the frame once; `layout` tells its listeners each step, so a widget that draws with `sideWidth` or `panelSize` listens to it.
- **Remembered.** Only through `layout`, by section; the frame never calls `load` and draws at once, following the layout when it has been read. With
  `section` and `onSection` the app owns the section (from the address, say): the frame shows it, calls `onSection` on a choice, and neither reads nor writes
  `ShellLayout.section`; an unknown one shows the first section.
- **From above.** What is bound around the frame (shortcuts, a menu bar) reaches it through `ShellFrame(controller:)`. At start the frame holds the focus itself, so a
  shortcut bound above it works before any click.
- **Keys.** Back (the key or the gesture) closes the drawer, a sheet or a full-screen panel, then asks a route in the frame (its `PopScope` may refuse) or the section shown (a `PopScope` in it), before the app's own routes. Tab runs
  bar, rail, side, main, right, bottom, dock, from the bar at start; Tab stays in a sheet or a full-screen panel. Right to left mirrors the frame.
- **Screen reader.** Every part of the frame is read out in every form; a route pushed in the main view hides that view alone; under a sheet or a full-screen
  panel nothing is; a closed panel is not. The main view is a semantics container of its own, since a route's barrier silences what was painted before it.
  A panel's body forgets its old place in the semantics tree when it moves to another (`test/shell/semantics_test.dart`).
- Words: `more`, `windowRefused(why)`, `tryAgain`, `resizeSide`, `resizePanel(title)`, `panelWindow`, `panelBack`, `panelPlace`, `panelPlacement(placement)`, `panelFocus`,
  `panelRestore`, `panelClose`. Goldens: `flutter test test/shell/frame_golden_test.dart --update-goldens` (`test/goldens/shell_*.png`).
- Measured with `tool/browser_test/shell_frame.mjs` (the test app opened with `?shell`; 8 cases) in Chrome 159, Edge 159 and Firefox 162.0 on Windows,
  headless: the panel's button sends it out to a pop-up in the click, the page gives its room back, typing reaches the panel's field in the pop-up,
  the pop-up's own button and the driver closing the pop-up each bring the panel back beside the main view, and typing reaches it there; what was typed goes out and
  comes back with it. With semantics turned on by a click on the engine's placeholder, Tab reaches the selected rail entry and Down and Up the next
  and back, and `document.activeElement` is that entry's element each time. Clicks, keys and
  typing are the browser's own input. Not measured: Safari, a person closing the window by its title bar (the driver closes it).
- Tests: `flutter test test/shell`.

## Files and links

`package:caney/window_files.dart` (also in `caney.dart`): take files dropped or pasted, ask for files, open a link and save a file, from the page
and from every window of the app. Each works through the window of the widget it is given, which in a browser is the window the person's click
was in: a browser opens a tab or a chooser only for the window that has the click, and `url_launcher` and the usual file pickers use the page's.

```dart
abstract interface class WindowFile {                    // a file the person gave; read when asked, never before
  String get name;  String? get mimeType;  int? get size;
  String? get path;                                      // on a desktop; null in a browser
  Future<Uint8List> readAsBytes();
}

class FileDropArea extends StatefulWidget {
  const FileDropArea({required void Function(List<WindowFile> files) onFiles, bool enabled = true,
      Widget Function(BuildContext, bool over, Widget child)? builder, required Widget child});
}
class FilePasteArea extends StatefulWidget {
  const FilePasteArea({required void Function(List<WindowFile> files) onFiles, bool enabled = true, bool alsoWithText = false, required Widget child});
}

Future<List<WindowFile>> clipboardFiles(BuildContext context, {bool alsoWithText = false});   // what a paste would give now; empty for none
Future<PasteAnswer> clipboardText(BuildContext context, {Duration timeout = const Duration(seconds: 5)});
Future<bool> copyText(BuildContext context, String text, {Duration timeout = const Duration(seconds: 5)});   // true: it is there
Future<PickAnswer> pickFiles(BuildContext context, {bool multiple = true, List<String> accept = const []});
Future<bool> openLink(BuildContext context, Uri address);            // true: asked for; false: refused, so show the address
Future<bool> openLinkWhen(BuildContext context, Future<Uri> address);  // for an address not known yet at the click
Future<SaveAnswer> saveFile(BuildContext context, {required String name, required Uint8List bytes, String? mimeType, String? folder});
sealed class PickAnswer {}   // PickedFiles(files), PickCancelled(), PickRefused()
sealed class PasteAnswer {}  // PastedText(text), '' for none; PasteRefused(), PasteUnanswered()
sealed class SaveAnswer {}   // Saved(path), SaveCancelled(), SaveRefused()

// package:caney/testing.dart, not in caney.dart: drops and pastes in an app's widget test, off the web
final class TestDesktopFiles {
  TestDesktopFiles({List<WindowFile> Function(List<String> paths)? filesOf, bool answersLate = false});   // in place until dispose; one at a time
  void answer();                                    // answersLate: answers the reads that wait; StateError when none does
  bool listening({int? viewId});                                               // an area of the view takes drops
  bool over(List<String> paths, Offset where, {int? viewId, bool copyAllowed = true});   // true: an area there would take them
  void leave({int? viewId});
  bool drop(List<String> paths, Offset where, {int? viewId, bool copyAllowed = true});   // true: an area took them
  void copy({List<String> paths = const [], Uint8List? picture, String? text});          // the clipboard a paste key reads
  set clipboardHeld(bool held);   int get clipboardReads;   List<String> get said;   void dispose();
}
```

- **Where an area listens.** In the document of the window its view is drawn in (`View.maybeOf(context)`; the page's when there is no view), looked
  up again when the widget moves between the page and a window: the old document's listener goes and the new one's comes. One pair of drag
  listeners and one paste listener answer for all the areas of a document, and let go of it when none is left.
- **A drop goes to what the person sees.** Flutter's hit test at the point, in that view, decides: the innermost `FileDropArea` on the path takes
  it, so a tab kept under `Offstage`, a place under a dialog and one scrolled out of sight take nothing. The area counts wherever its box is
  (`MetaData`, translucent). `builder` is told whether a drag of files is over the area. Each file goes to one place only.
- **A file dropped anywhere else never opens in the browser.** `WindowsHost` (`wrap` and `run`) answers every drag of files over the page's document
  from the first build, and over each undocked window's document from the moment the window exists, whether or not an area is drawn there: the
  drag is cancelled and its drop effect is `none` (the browser shows that it cannot be dropped), the drop is cancelled and given to no one. A
  drag with no files in it (text dragged inside a field) is the browser's own. The listeners go with the window.
- **A paste goes to the innermost `FilePasteArea` that has the focus**, and to none when nobody has. Only the `paste` event is read, never the
  clipboard by itself (a browser may ask the person first, and that question was seen to hang in an undocked Firefox window): a paste button
  calls `clipboardFiles`. A paste of files alone is given and cancelled, so nothing goes into the field. A paste that carries text (a non-empty
  `text/plain`) as well is the field's: the text goes in, and the files are given only with `alsoWithText` (cells copied from a spreadsheet carry
  a picture of themselves nobody asked for; a message box may want the picture beside the text). A paste of text alone is left alone.
- **No wait without end.** A browser that refuses a chooser says nothing, so `pickFiles` first asks `navigator.userActivation` whether the click
  still counts and answers `PickRefused` at once when it does not. Called later than the click, each call works while the browser still counts it
  (a few seconds, its own rule) and answers "refused" (`false`, `PickRefused`) once it does not. `pickFiles` builds an `<input type="file">` in
  the view's document with `multiple` and `accept` as given; it answers `PickCancelled` on the input's `cancel` event, on a change with no file, and when the window closes before an answer.
- **`clipboardFiles`** is for a Paste button, which has no key to hold and no paste event: it answers the files a paste would give now, by
  the paste's rules (files alone; beside text only with `alsoWithText`), whatever has the focus, and needs no `FilePasteArea`. On a desktop
  it reads through the paste's own reader (Windows' clipboard, macOS' pasteboard, GTK's clipboard), on no thread or lock of its own: a
  clipboard another program holds (tried as a paste tries it) or that does not answer in 3 seconds (Linux) gives none, and a read that
  fails is reported to `FlutterError.reportError` and gives none. In a browser it calls the view's window's `navigator.clipboard.read()`
  before anything is awaited, so call it in the click; an `image/*` item is a `WindowFile` named `image.<subtype>` (`image.png`) with
  its type and size and no path, a non-empty `text/plain` is text, and files copied in a file manager are not offered by the browser's
  clipboard at all. No `navigator.clipboard` (a page that is not secure), a refusal (`NotAllowedError`) or a failed read gives none; it
  never throws.
  Checked in Chrome, Edge and Firefox, in the page and in a window it opened, from a click: a picture is given as `image.png`, text alone
  gives none, and a picture beside text is given only with `alsoWithText`. A refusal set in the browser gives none in Chrome and Edge (not
  checked in Firefox, whose driver cannot set it). The content there is the page's own; what a browser asks the person before it reads
  another program's, and Safari, are not checked.
- **`clipboardText`** is for a Paste button and a paste key the app handles itself, and always answers: a browser may ask the person
  first and say nothing while they do not answer, so after `timeout` it is `PasteUnanswered` and what comes later is dropped. Outside a
  secure context, and for any refusal, `PasteRefused`: say that the keyboard's paste still works. A paste key into a text field is the
  platform's and needs none of this.
- **`copyText`** answers whether the text is on the clipboard, where Flutter's `Clipboard.setData` awaited by nobody says nothing: on false,
  show the text to be selected. In a browser it is written through the clicked view's own window, and by that document's copy command where
  the clipboard is refused to a script (a page that is not on https).
- **`openLink`** takes `http`, `https` and `mailto`; anything else is an `ArgumentError`, thrown by the call itself. In a browser it clicks, in the
  view's document, a link with `target="_blank"` and `rel="noopener"` (a `mailto` link has no target). `true` means the click still counted and
  the tab was asked for; with `noopener` a browser answers the same whether it opened one or not, so nothing says it was seen to open.
- **`openLinkWhen`** is for an address that comes after the click. In a browser it opens an empty tab in the click itself, cuts its `opener`, and
  sends it to the address when that arrives: opened after an `await`, a browser takes it for a pop-up nobody asked for. A future that fails closes
  the tab and its error reaches the caller; an address that is not allowed closes it too and is an `ArgumentError`; a window the person closed
  meanwhile closes it. A tab the person closed gets nothing and the result is `false`. Without a click that counts it is `false` at once, and
  nobody awaits the future but the caller. A `mailto` address closes the tab and goes to the mail program.
- **`saveFile`** takes a file name and nothing with a place in it: an empty name, `.`, `..`, a `/`, a `\`, a `:` or a control character is an
  `ArgumentError`, on every platform. In a browser the bytes are downloaded through a link with `download` in the view's document;
  `Saved.path` is null because a browser says neither where nor whether the person kept it (`SaveRefused` when the document has no body).
- **Desktop.** `pickFiles` and `saveFile` are `file_selector` (1.0.0 and later), `openLink` and `openLinkWhen` are `url_launcher` (6.2.0 and
  later; 6.3.3 with web 2.4.3, windows 3.1.6, macos 3.2.6, linux 3.2.3 and platform interface 2.3.2 is accepted). A `WindowFile` has its `path` and
  its `size` is read from the file system when the object is made; `mimeType` is null. `accept` is one type group: `.pdf` an extension, a
  `type/subtype` or a wildcard (`image/*`, `audio/*`, `video/*`, `text/*`) itself with the extensions caney knows for it. Windows' dialog filters by
  extension alone, so there one media type caney knows no extension for means no filter: a file asked for is never hidden. Without `folder`, `saveFile` asks (`SaveCancelled` when the person closes the dialog, `SaveRefused` on a
  platform with no save dialog) and writes where the person chose. With `folder` it saves there without asking, makes the folder if it is not
  there, and never writes over a file that is there: the new one is `name (2).ext`, `name (3).ext`, taken with an exclusive create so that two
  saves at once do not meet; `Saved.path` is where it went. A failed write throws a `FileSystemException`. `openLinkWhen` awaits the address and
  then opens it; a desktop has no pop-up rule. The dialog's owner window and the program that opens an address are the platform's choice.
- **Drops on Windows.** Dart over `dart:ffi`, no plug-in and no native code: each window that has a `FileDropArea` gets one `IDropTarget`
  (`OleInitialize`, `RegisterDragDrop`) on its top-level window, whoever asks; OLE finds it from the view's `FLUTTERVIEW` under the pointer
  through its parent. It goes (`RevokeDragDrop`) with the last area of the window, and as the window is destroyed: a `WH_CALLWNDPROC` hook of
  the thread sees `WM_DESTROY` before the window's procedure and returns before it runs, since the runner's own window shuts the engine down
  in that procedure, where no Dart call may be under way. Its memory goes with the last `Release`. The same hit test as in a browser picks
  the area. Files are `CF_HDROP` (UTF-16 names of any length, narrow ones in the system's code page): the effect is copy over an area when the
  source allows a copy, and none elsewhere. A drag with no `CF_HDROP` (an Outlook attachment, a file inside an archive, a picture from a
  browser: `CFSTR_FILEDESCRIPTOR` and contents, no path) is not taken: effect none, and no area is told. `builder` is told `over` true while
  the drag is over the area and false when it leaves it, leaves the window, drops, when the area is turned off and when the window closes.
  OLE's point (physical screen pixels) is made the view's logical point at the scale of the view's window then (`GetDpiForWindow`), so a
  window moved to a screen of another scale is followed. A `WindowFile` dropped has its `path`, its `size` read when it is made, and no
  `mimeType`. A folder dropped or pasted is given as well (an app may want its path), with a null `size` and bytes that cannot be read:
  `readAsBytes` throws a `FileSystemException`, and `FileSystemEntity.isDirectorySync(file.path!)` tells one.
  - OLE calls a target on the thread that registered it, from that thread's message loop. Flutter on Windows runs Dart on that thread (the
    UI thread merged with the platform thread, its default): calls made in the process and from another process through COM's
    marshalling were measured to reach the target's `NativeCallable.isolateLocal` functions on the window's thread. Where Dart runs on
    another thread (`GetWindowThreadProcessId` of the window is not `GetCurrentThreadId`), nothing is registered and `debugPrint` says so
    once.
  - A window that has a drop target already (another plug-in's, on the top-level window or on its `FLUTTERVIEW`) is left alone and
    `debugPrint` says so once; caney never revokes another's target. An error thrown by an app's `onFiles` or `hit` goes to
    `FlutterError.reportError`, and OLE gets `E_UNEXPECTED`. An `onFiles` may close the window it was dropped on: the target is revoked
    and let go before OLE's `Drop` returns, and nothing reads it after.
  - A hot restart ends the isolate whose callables the hook and the target call. The hook is let go then by a `NativeFinalizer` on
    `UnhookWindowsHookEx`. The target stays with OLE, so each target is named by a window property of caney's own, `CaneyDropTarget`, beside
    OLE's `OleDropTargetInterface`; the next isolate that registers on the window and finds the two naming the same object points it at its
    own code, with a key that names no target, revokes it (its `Release` calls meet live code), frees it, balances the earlier
    `OleInitialize` and registers its own. A pasted file keeps nothing with Windows: the clipboard is opened, read and closed in one call.
- **Pastes on Windows.** Ctrl+V and Shift+Insert, while the focus is inside a `FilePasteArea`: the areas hear the key before the focus tree
  does (one `FocusManager.addEarlyKeyEventHandler` while any area is there), so before a field that handles the key itself and before the
  app's paste shortcut (`WidgetsApp`'s `DefaultTextEditingShortcuts`); the innermost focused area decides once for all. The clipboard gives files (`CF_HDROP`, with paths), else a picture: `PNG`, else `CF_DIBV5`, else `CF_DIB` (1, 4 and 8 bits with a
  palette, 16 and 32 with masks, 24, and one that holds a PNG; run-length and JPEG bitmaps are no picture), as a `WindowFile` named
  `image.png`, `image/png`, with no path; a bitmap is made into a PNG in Dart, in another isolate, when it is read, and its `size` is null.
  With text on the clipboard as well (a non-empty `CF_UNICODETEXT`) the key goes on to the field and the files are given only with
  `alsoWithText`; with files alone they are given and the field gets nothing; with text alone the clipboard is not opened. The clipboard is
  opened only for files or a picture, and always closed; while another program holds it, it is tried 10 times 10 ms apart, then nothing is
  pasted and the key goes on.
- **Drops on macOS.** caney's macOS plug-in (`CaneyPlugin`, the passkeys' plug-in; Swift Package Manager and CocoaPods alike) puts a
  drop view over the Flutter view of each window that has a `FileDropArea`, whoever asks, and takes it away with the last area. The view is
  transparent to the pointer, the size of the Flutter view, and registered for file URLs and promised files. AppKit asks it for the
  operation as the drag enters and moves, and it asks Dart at once: Dart runs on the main thread (Flutter's merged threads, the default),
  so the call is synchronous, through an isolate-local `NativeCallable`, and the answer is exact. The plug-in gives the addresses of its C
  functions to Dart over the channel `caney/files` (no symbol looked up, none the linker may strip); areas built before it answers attach
  when it has. Dart finds a view's window with the engine's `InternalFlutter_Window_GetHandle`, as Flutter's windowing does. The same hub
  as on Windows decides: the innermost area at the point, once, copy where the source allows a copy and none elsewhere, `over` told as on
  Windows; the point is the view's own (logical pixels, y downwards, at the window's backing scale). Files are file URLs with their paths
  (a file reference URL resolved), as macOS gives them: decomposed, so a file Dart wrote as `Ñandú.txt` (one letter `Ñ`) comes back
  with `N` and a combining tilde, the same file to the file system and not the same string; each one's security scope is opened at
  the drop and left open, so a sandboxed app reads it whenever it asks. Files only promised (`NSFilePromiseReceiver`: Mail, Photos, a picture from a browser) are refused and `debugPrint` says so once.
  A view that another plug-in registered for drags (the Flutter view, the view holding it, or a view in that one of any size) is left
  alone and said once; Flutter's text input view, of no size, is not counted. A window that closes tells its areas once, and nothing
  after. Where Dart does not run on the main thread (`FLTEnableMergedPlatformUIThread` false) no drop view is put and `debugPrint` says so
  once. As the isolate ends (a hot restart) a `NativeFinalizer` tells the plug-in to forget the callable; a drop view left in a window
  calls nothing until the next isolate attaches it, and answers none meanwhile. Once the app terminates
  (`NSApplicationWillTerminateNotification`, when the engine ends Dart, before AppKit closes the windows left) no drop view calls
  Dart again. A folder is given as on Windows.
- **Pastes on macOS.** Cmd+V while the focus is inside a `FilePasteArea` (a Mac has no Insert key, and Flutter binds Shift+Insert to
  nothing there; Ctrl+V is no paste), decided as on Windows. The general pasteboard gives file URLs with their paths, else a picture: `PNG`
  as it is, else `TIFF` made into a PNG (ImageIO, in another isolate) when it is read, as `image.png`, `image/png`, no path. Text is the
  pasteboard's string: with files, text whose every line is the name, path or address of one of them (Finder puts the names beside the
  files it copies) is theirs and not the person's, so the paste is one of files alone; any other text makes it the field's, as the rule
  says. The text is compared in the decomposed form the paths have, so a name written precomposed names its file. The picture is read
  only when it will be given.
- **Drops on Linux.** GTK 3 over `dart:ffi` in the app's process, no plug-in and no native code. Each window that has a
  `FileDropArea` makes its `FlView` a drag destination (`gtk_drag_dest_set` with no default behaviour, `text/uri-list`, copy), whoever
  asks, and stops being one with its last area; the signals (`drag-motion`, `drag-leave`, `drag-drop`, `drag-data-received`,
  `destroy`) are `NativeCallable.isolateLocal` functions connected with `g_signal_connect_object` to an invisible widget of the
  isolate's own. A hot restart leaves that widget, and GTK would call the ended isolate's code through it: its address is kept on GDK's
  default display, and `WindowsHost` destroys it as the app starts again. An app with no `WindowsHost` lets it go at its first area.
  Flutter's own windows made in Dart do not survive a hot restart on Linux; the runner's window does.
  The view is found among GTK's toplevels by its engine (`PlatformDispatcher.engineId`) and view id. Dart must run on GTK's thread
  (Flutter's merged threads, the default); where it does not, nothing is registered and `debugPrint` says so once. A view that another
  plug-in made a drag destination is left alone and said once. The same hub as on Windows decides: the innermost area at the point,
  once, copy where the source allows a copy and none elsewhere, `over` told as on Windows; GTK's point is the view's logical point, at
  any scale. The addresses are asked for at the first motion and the motion is answered when they come; GTK 3 on Wayland keeps one
  drop context for every drag of a pointer, so a drag after one that left asks again and passes over an answer still due to the earlier
  one. A drop takes `text/uri-list` (RFC 2483): `file`
  addresses with no host, `localhost` or this machine's name, percent-decoded; another host, an address of no file, an escaped `/` or
  zero and a fragment are left out. A name whose bytes are not UTF-8 is given with U+FFFD for each bad byte, so its `path` names no
  file on the disk. A source that offers only the desktop portal's `application/vnd.portal.filetransfer` (a sandboxed one) is not taken
  and `debugPrint` says so once; beside `text/uri-list` it changes nothing. A folder is given as on Windows. An `onFiles` may close its
  window: GTK keeps the drop until it is finished.
- **A hang of Flutter's engine on Wayland with software drawing.** Now and then (1 start in 22 with two windows, Mesa 26.2 `llvmpipe`,
  sway) an app stops answering as its windows open: the raster thread waits in Mesa (`swrast_update_buffers`) for a free buffer with the
  engine's lock held, and GTK's thread waits for that lock in the view's size-allocate. No code of caney's is in either stack.
  `check_linux.sh` starts the app again after this hang alone, known by its stacks, and says so. Not tried with a graphics card.
- **Pastes on Linux.** Ctrl+V and Shift+Insert while the focus is inside a `FilePasteArea`, decided as on Windows. GTK's clipboard
  answers later, so the key is held: its targets are kept as the clipboard changes owner, a paste of text alone goes on to the field at
  once, and one that may carry files is read (never blocking GTK's thread) and then either gives the files or gives the field a paste
  (`PasteTextIntent`) when the modifiers have been let go, and otherwise the key itself, sent up from the focus as the focus tree sends
  it, so a field with a handler of its own has it; after 3 seconds with no answer the field gets it so too. `onFiles` runs first and
  the field gets the key in the same turn, as everywhere; the held key may be up by then (a quick tap), so `HardwareKeyboard` does
  not tell a paste key from a Paste button. A widget test has this with `TestDesktopFiles(answersLate: true)`. Files are
  `x-special/gnome-copied-files` (a file manager's copy or cut), else `text/uri-list`, by the drop's rules; else a picture: `image/png` as it is, else `image/bmp`,
  `image/x-bmp`, `image/tiff`, `image/jpeg` or `image/gif` made into a PNG by GDK's pixbuf loaders in another isolate when it is read,
  as `image.png`, `image/png`, no path. Text is `UTF8_STRING`, `text/plain;charset=utf-8` or `text/plain`: with files, text
  that only names them (the macOS rule: every line the name, path or address of one) is theirs, and other text makes the paste the
  field's.
- **`desktop_drop` is not a dependency.** Measured on Windows 11 (Arm64) with `desktop_drop` 0.8.4 and Flutter's windowing: the plug-in
  registers its `IDropTarget` on the one `FLUTTERVIEW` window its registrar names, the first window's, so a second window has none, and its one
  channel carries no view id: a drop on the first window was told to the `DropTarget` widget in the second window as well.
- **Measured on Windows** 11 (Arm64) with `tool/desktop_test/check.ps1` and the app beside it (`tool/desktop_test/app`, two windows, a drop
  area inside another, one under `Offstage`, a field in a paste area): 62 checks a run, 5 runs, each ending with exit code 0 after the
  second window closed and the main one was closed, with the app's windows behind another program's. Drops: the registered target, found
  as the window's `OleDropTargetInterface` property, is called in the app's process on its own thread with a data object the shell makes
  for real files (`SHCreateDataObject`), and from another process: the target marshalled (`CoMarshalInterface`) and called by the script
  through COM with the shell's data object of its own, which reaches the app through its message loop. Each window's drop reaches that
  window's area alone, the point decides between the two areas, over is told, the effect is copy or none, a source that only moves gets
  none, the hidden area takes nothing, a folder is given with its path and no size and its bytes throw, an `onFiles` that closes its window
  (the target revoked before `Drop` returned) or takes the window's areas away answers copy and the target goes, the target of a closed
  window is gone and the first window still works. Pastes of files (Ctrl+V and
  Shift+Insert), a PNG, a bitmap, text, and text with a bitmap in each window: `WM_KEYDOWN` and `WM_KEYUP` posted to the view's window with
  the thread's keyboard state saying which modifier is down. The pastes read a stand-in that holds the formats in memory, so the person's
  clipboard is left alone; the keys, the reader's choice of format and the areas are the app's own. `check.ps1 -Clipboard` uses the system's
  clipboard, puts its text back, and stops before changing one that holds anything but text.
  `tool/desktop_test/restart.ps1` runs the app under `flutter run` (debug), restarts it three times by writing `R` to its input, and then
  drops a file through each window's registered target and pastes in each window: 21 checks, exit code 0 (25 with the notices' own).
  The engine destroys the windows made in Dart at a restart and the app opens its second window again at each start; with
  `-DartMainWindow` the main window is one of them, made again by the app. Without any area the same run passes, so Flutter's
  windowing alone survives the restarts. With the finalizer left out the first restart ends the app with `0xC000041D`; with the takeover
  left out a drop after the restarts calls the earlier isolate's target and ends it with `0xC0000005`.
  Not measured: a drag with the mouse (`DoDragDrop` from Explorer), the system clipboard (the process that ran the script could not open
  it, a job object limiting it), a long path in the app (in `flutter test` only), a screen of another scale, and x64 Windows.
- **Tested on macOS** 15.7.7 (x86_64, a virtual machine whose display adapter has no Metal), Xcode 16.4: `flutter test` of the Dart side
  with stand-ins for the plug-in (`test/window_files_macos_test.dart`, 25 cases); `tool/desktop_test/macos_native` (44 checks), which
  compiles the plug-in's drop view and pasteboard reader without Flutter, puts the view over a plain view in an `NSWindow` in a logged-in
  session, and calls it as AppKit calls a drag destination with a stand-in `NSDraggingInfo`; and the test app itself, running, in the
  session of the person at the screen. Flutter's engine does not start without a Metal device (`Could not acquire Metal device`), so
  the app runs there over a Metal device that draws nothing (`tool/desktop_test/macos_no_metal/NoMetal.m`, loaded into the test app
  alone with `DYLD_INSERT_LIBRARIES`): `MTLCreateSystemDefaultDevice` answers an object that takes every message of the Metal protocols,
  so frames run through Impeller and nothing is drawn. Dart, layout, hit tests, Flutter's windowing, focus, keys, the channels and the
  plug-in are the real ones; pixels are not, and a picture the engine renders or decodes reads back empty.
  - `tool/desktop_test/check_macos.sh` (the native checks, then the app's `app/lib/check_macos.dart`; it uses the stand-in by itself
    where the Mac has no Metal): 10 runs of 60 checks, each ending with exit code 0, in the app's main window made in Dart and a second
    one made by Flutter's windowing. Drops through each window's drop view as AppKit calls it, the view's calls reaching Dart
    synchronously and the innermost area: over told, copy over an area and none outside every area, none for a source that only moves,
    the drop given once to one area with each path and size, a hidden area taking nothing, files only promised refused, a folder given,
    an `onFiles` that closes its window or takes its areas away. Cmd+V posted to each window as key events (with the left Command
    key's device bit, which the engine reads as the key held), from a pasteboard of the app's: files, files with their names as text
    (decomposed and precomposed), a PNG, a TIFF made into a PNG, files with other text, text alone, text with a picture, Ctrl+V. Drag
    sessions that AppKit runs itself, from a small window of the app's to a point of each Flutter window: AppKit's own search finds the
    drop view and the files come from the session's pasteboard, copy over the inner area and none in the margin. And a quit with a
    drop area in a second window, exit code 0.
  - `tool/desktop_test/restart_macos.sh` (the debug app started by the script, over the stand-in, hot restarted three times through
    `flutter attach`, then the same drops, pastes and drag sessions in both windows): 47 checks, exit code 0; after the restarts the
    app has its two windows and no window of an earlier start.
  - A real drag with the pointer was not made: macOS refuses a program's pointer events without the person's leave (Accessibility;
    `CGPreflightPostEventAccess` false, a posted move did not move the pointer), and no permission was changed. The drag sessions
    place the pointer (`CGWarpMouseCursorPosition`, which posts no event) and post their mouse events to the app's own queue. While
    AppKit runs such a session the main run loop's timers barely fire (once in a second, measured in a plain AppKit program), so an
    area was not always drawn as over before the drop: whether it is with a person's drag is not known.
  - Not seen: pixels, a Mac with Metal, Apple silicon, a sandboxed app's security scope, Finder's own drag or copy, Safari's or
    another app's drag, the general pasteboard (the checks use their own), a person's hand on the mouse or the keyboard.
- **Tests.** `TestDesktopFiles` (`package:caney/testing.dart`) puts stand-ins in place of the system's drops and clipboard, so a widget
  test of the app's own areas runs caney's rules as the app does and registers and reads nothing of the system. A point is the view's
  own, in logical pixels; a view is the implicit one unless `viewId` names another. `over` and `drop` answer as the system's effect
  would (copy or none); pump after them for a `builder` to draw `over`. A paste is `copy` and then the paste key pressed with the
  `WidgetTester` (Ctrl+V or Shift+Insert; Cmd+V when `defaultTargetPlatform` was macOS as the object was made); `clipboardHeld` is a
  clipboard another program holds. With `answersLate` the clipboard answers at `answer()`, as Linux's does: a key that may carry files
  is held until then, one of text alone is not. Files are made by `filesOf` (by default the file at each path, its size read from the disk when
  there is one); a picture is `image.png`, `image/png`, no path. `flutter_test` is not imported; in a browser the constructor throws
  `UnsupportedError`, since a browser gives drops and pastes through its document.
- **Cost of the two packages.** Measured on the web test app (`flutter build web --release`): `main.dart.js` 1,842,808 to 1,844,959 bytes
  (+2,151) and the licence list `assets/NOTICES` 1,384,177 to 1,397,543 bytes (+13,166, +249 lines), which now names `cross_file`,
  `plugin_platform_interface` and the `file_selector` and `url_launcher` packages with their platform packages (the app's plug-in registrant
  includes `file_selector_web` and `url_launcher_web` whether or not the app calls them); the licences are the Flutter team's BSD-3-Clause.
  Every app that depends on caney gets them, on every platform.
- **Measured** with `tool/browser_test/window_files.mjs` (81 cases in Chrome 159 and Edge 159; 75 in Firefox 162.0.2, 6 not measurable), each in the page
  and in an undocked window, the app drawn by `tool/browser_test/app` with `?files`. What is the browser's own and what the test makes:
  over the DevTools protocol the drop is the browser's own drag input (`Input.dispatchDragEvent`); over WebDriver BiDi there is none, so the
  test makes `dragenter`, `dragover` and `drop` events with a `DataTransfer` that holds the files, which is weaker (a browser opens nothing for
  such events, so "the file does not open" is read from the events' `defaultPrevented`, and the drop effect from the drag's data). Every paste is an
  event made by the test, and the chooser's cancel over the DevTools protocol is a `cancel` event made by the test. Firefox cancels the input as
  WebDriver takes its dialog, before the driver sets the files, so a chosen file cannot be told from a cancel there: the four "chosen" cases, and the two of a clipboard refused by a setting its driver cannot make, are
  not measurable, and "called later" is measured by the chooser opening. Clicks are the browser's own pointer input. Not measured: a real
  clipboard in Chromium and Firefox (a person's paste of a picture), a real drag from the operating system into Firefox, a page in a frame.
  In Safari 18.6 on macOS 15.7, by hand-written calls to its driver, from the page and from a window: `openLink` and `openLinkWhen` open the
  tab, whose page has no `opener`; a file on the system clipboard pasted with Cmd+V reaches the area, also when the clipboard holds the
  file's name as text beside it, which Safari leaves out of the paste. Not measured there: drops, `pickFiles`, `saveFile`. Not measured in
  Chrome and Firefox on a Mac: whether they give that name as text, which would make it a paste of text and files.

## Notices when no window is looked at

`package:caney/notify.dart` (also in `caney.dart`): show a notice outside the window, and only while no window of the app is looked at. The web,
Windows, macOS and Linux have a way in this version; every other platform answers `NotifyLeave.unavailable`, `show` answers false and
`lastProblem` says why in a sentence.

```dart
enum NotifyLeave { given, notAsked, refused, unavailable }        // unavailable: this platform or page has no way
final class AppNotice {                                           // value equality
  const AppNotice({required String id, required String title, String? body, bool silent = false});
}                                                                 // the same id replaces the one shown
abstract interface class AppNotifier {
  factory AppNotifier({required String appName, String? appId, String? appIcon}); // this platform's; appIcon: Windows' alone
  ValueListenable<NotifyLeave> get leave;
  Future<NotifyLeave> ask();                                      // in the person's click
  Future<bool> show(AppNotice notice);                            // false: not shown, and `leave` or `lastProblem` says why
  void withdraw(String id);                                       // an id not shown is nothing
  Stream<String> get opened;                                      // the id chosen, once; the page is brought to the front first
  String? get lastProblem;                                        // why the last ask or show failed; null after one that did not
  void dispose();                                                 // withdraws what it shows
  static void forget({required String appName, String? appId});   // takes away what showing left on the machine (Windows, macOS)
}
final class NotifyWhenAway {
  NotifyWhenAway({required AppNotifier notifier, required ValueListenable<bool> attended});   // attended: AppWindows.attended
  Future<bool> show(AppNotice notice);   void dispose();                                      // dispose leaves the notifier alone
}
```

- **Nothing before the first use.** Creating an `AppNotifier` asks for nothing and registers nothing; no question, notice or permission
  watch exists until `ask`, `show`, or a listener on `leave`.
- **`ask` belongs in the click that starts the long job**, not at the app's start: Firefox and Safari take the question only inside a
  click, and a person asked with no reason says no. `ask` puts the question before it awaits anything, so call it from the handler.
  Asked outside a click, a browser leaves the answer `notAsked` (Chrome headless: at once; Firefox: no prompt). A question is put only
  while `leave` is `notAsked`; a `refused` answer is the person's, to change in the browser's settings.
- **`leave`** is read from the browser each time `value` is read, so it is right whoever changed it. Where the browser tells
  (`navigator.permissions`), listeners are told when the person changes it in the browser's settings while the page is open; the watch
  is registered by the first listener and let go with the last. Where the browser does not tell, `value` is still right when read.
- **Web.** The page's own `Notification`, no service worker, no push: `tag` is `<appId or appName>:<id>`, so one id replaces one notice,
  a click brings the page to the front (`window.focus()`, the opener's, whichever window asks) and closes the notice, then `opened` gives
  the id. A hidden or minimized page still shows a notice; **a closed page shows nothing**. A page in a frame, not on https or localhost,
  or in a browser with no `Notification` is `unavailable`, with the reason in `lastProblem`. A browser that has the object and refuses its
  constructor (Chrome on Android) makes `show` false with a `lastProblem`, never an exception. iPhone and iPad pages have it only when
  added to the home screen: not measured, so assume `unavailable`.
- **Windows.** A toast through the Windows Runtime over `dart:ffi` (`RoGetActivationFactory`, `HSTRING`), no plug-in, no native code
  and no Start menu shortcut. Its application id is `appId` (1 to 128 letters, digits, dots, dashes and underscores; an `ArgumentError`
  otherwise), else `caney.` and those characters of `appName`: it depends on the name alone, so it is the same across runs, updates and
  moves of the program, and so is the person's choice for it. The first `show` registers it: the key
  `HKEY_CURRENT_USER\Software\Classes\AppUserModelId\<id>` with `DisplayName` = `appName` and, given `appIcon`, `IconUri` = that path
  (each one an installer wrote stays, but an `IconUri` naming a file on a drive that is gone gives way: the program moved, or an update
  has another folder); Windows then
  keeps its own record of the id, with the person's choice, under
  `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Notifications\Settings\<id>`. Both stay when the app ends: **`forget`
  removes both and the id's toasts** (for an uninstaller; a notifier that shows again registers again). Reading `leave` and `ask` write
  nothing. The toast is `ToastGeneric` with the title and body as text, escaped whatever they hold (markup, and what XML 1.0 cannot hold
  as U+FFFD), and `<audio silent="true"/>` for `silent`; `Tag` is the id (a hash of it past 64 characters), `Group` is `caney`, so one id
  replaces one toast; `withdraw` and `dispose` remove it from the notification history (`RemoveGroupedTagWithId`).
  - **An id used before.** An app that had shown toasts under the id through another package, with a Start menu shortcut of that id, was moved
    to caney (Arm64, a debug build): Windows kept its setting for the id (Enabled; one switched off was not tried), the shortcut stayed as it
    was, the toasts came, and Windows' settings held one entry.
  - **A toast outlives the app.** One the app did not withdraw stays in the notification centre after the process ends, and nothing
    opens it then: no process hears its click, and caney registers no activator for the id to start one. So `dispose` the notifier
    before the app exits (its toasts go with it). A later run's `withdraw` takes away only what that run showed; its `show` of the same
    id replaces the toast, and `forget` takes every one of the id away.
  - `leave` is `ToastNotifier.Setting`, read each time: enabled, or no record yet (`ERROR_NOT_FOUND` before the first toast), is `given`;
    off for the app, off for every app, off by a policy and off by the manifest are `refused`, `lastProblem` naming which. `ask` puts no
    question and answers that. Windows tells no change, so listeners are told when an `ask` or a `show` finds one.
  - The click (`ToastNotification.Activated`) comes on a thread of Windows' and its delegate returns an HRESULT, so neither an
    `isolateLocal` callable (wrong thread) nor a `listener` (no return value) may be the delegate. The delegate is a COM object of Dart
    on the window's thread, an STA (the runner's `CoInitializeEx`), marshalled once into the MTA (`CoIncrementMTAUsage`, then
    `CoMarshalInterThreadInterfaceInStream` and, in a helper isolate, `CoGetInterfaceAndReleaseStream`); the toast is made, given that
    proxy and shown in a helper isolate, in the MTA. Whichever MTA thread calls the proxy, COM delivers the call through the window's
    message loop, so the delegate's Dart runs on the window's thread; its HRESULT goes back to the caller. A click restores the main
    window when it is minimized, calls `SetForegroundWindow` (Windows may refuse it to a process without the foreground), takes the toast
    away and gives the id.
  - The main window, which a click restores, is the one made by `WindowsHost.run(mainWindow:)`, else the view with the lowest id that
    has a window: view 0 under the stock runner; with a runner that makes no view, the first window the app made (the engine still names
    a view 0 to Dart then, with no window behind it).
  - `unavailable`, with the reason: no window of Flutter's yet (a test host, or `main()` before the first window), Dart on another
    thread than the window's (`GetWindowThreadProcessId`), a window thread in the MTA, or no toast class in Windows. Never an exception.
    The last three are kept for the process; "no window yet" and a COM call that failed while making the click's proxy are asked again
    at the next read, so a notifier made in `main()` is `given` once the window is there.
  - The delegate lives as long as the process; its address and its proxy's are in the process's environment variable
    `CANEY_TOAST_HANDLER`. After a hot restart the isolate that makes the next `AppNotifier` points it at its own code, so a click on a
    toast of the earlier isolate meets live code and gives no id. A click between a restart and that `AppNotifier` reaches the earlier
    isolate's code (a debug run only). A process the app starts inherits the variable, and Windows cannot keep one variable from a
    child, so the value begins with the process's id and creation time (an id is used again) and one that names another process is not
    read: the child makes its own delegate.
- **macOS.** `UNUserNotificationCenter` through caney's macOS plug-in (`CaneyPlugin`, channel `caney/notices`, `CaneyNotices.swift`).
  The app must be an application bundle with a bundle identifier: `UNUserNotificationCenter.current()` ends a process that has none (an
  Objective-C exception), so caney checks first and answers `unavailable` with the reason. For macOS to put the question the app must be
  signed (ad hoc is enough) and known to LaunchServices, which an app in a temporary folder (`/private/tmp`) is not: from there macOS says
  "Notifications are not allowed for this application", from the person's Applications folder it asked. Where it will not, `ask` is `unavailable` with macOS' words in `lastProblem`. A build without the plug-in (a unit test, a runner
  that did not register it) is `unavailable`, never an exception. `appName` and `appId` are not used: macOS knows the app by its bundle.
  - Making the notifier and registering the plug-in touch no centre; the first read of `leave`, `ask` or `show` does.
  - `leave` is `getNotificationSettings`: not determined `notAsked`; denied, or authorized with its alerts off or the alert style None,
    `refused` (`lastProblem` says which); authorized, provisional or ephemeral `given`. The centre tells nobody of a change, so it is read
    again at each `ask` and `show` and as the app becomes active, and listeners are told when the answer differs. **Until the first
    answer has come `leave` is `notAsked`** (the first read starts it): an app that then calls `ask` gets the truth, and no question is
    put to a person who was asked already.
  - `ask` calls `requestAuthorization` for alerts and sounds, and only while the person was not asked. `show` before that is false and
    says so in `lastProblem`; it puts no question. A refusal is `refused` also when macOS gives an error beside it: an error alone, with
    the person still not asked, is `unavailable`.
  - A notice is a request with no trigger whose identifier is `caney.notice:` and the id, so the same id replaces it and the app's own
    requests are never taken for caney's; `silent` has no sound, else the default one. Shows run one after another, and a `withdraw`
    while one is under way leaves nothing. `withdraw` removes the request pending and delivered; `dispose` withdraws what it showed.
    `forget` removes every request of caney's, pending or delivered, whichever run showed it; nothing more: the person's choice for the
    app is macOS' and stays.
  - **The delegate.** The centre has one delegate, which it holds weakly. At its first `show` caney's becomes it and keeps the one that
    was there: whatever is not caney's (presenting, a click, the settings button) goes to that one as before, and with none the app's
    other notices are not presented while it is active, as with no delegate. **An app that sets its own delegate after caney's first
    `show` replaces caney's**: `opened` then gives nothing, and the app's delegate decides how caney's notices are presented while the
    app is active. Such an app sets its delegate before the first `show`, and caney passes on to it what is not caney's.
  - A notice of caney's is presented while the app is active too (banner, list and sound): whether a window is looked at is
    `NotifyWhenAway`'s to decide, not the platform's.
  - **The click.** The centre calls its delegate on a thread of its own; caney goes to the main thread before it touches anything. The
    main window (the one made by `WindowsHost.run(mainWindow:)`, else the view with the lowest id that has a window: the stock runner's)
    is brought forward first (the app unhidden and activated, the window deminiaturized, made key and ordered front), then `opened`
    gives the id once; when there is no window to bring forward the id is still given. macOS brings the app forward for a click by
    itself, so the attention it causes may withdraw the notice (`NotifyWhenAway`) before the click is told: a click on a notice this
    notifier withdrew still gives its id, once. A dismissal is not a click. A click on a notice
    that an earlier run or an isolate before a hot restart showed gives nothing.
  - **A notice outlives the app** in the notification centre. A click on one that starts the app, or that comes before the first
    `show` of the run, is dropped: caney is not the centre's delegate yet. `dispose` the notifier before the app exits, or `forget`.
  - After a hot restart the plug-in's calls (`clicked`, the settings read as the app becomes active) reach the channel handler of the
    isolate running then, and none reaches the one that ended. Once the app terminates (`NSApplicationWillTerminateNotification`)
    nothing is sent to Dart.
- **Linux.** `org.freedesktop.Notifications` on the D-Bus session bus over `package:dbus` (`^0.8.1`, pure Dart; no plug-in).
  - Before the first `ask` or `show`, nothing opens on the bus; `leave` reads `given` when `DBUS_SESSION_BUS_ADDRESS` is set or
    `$XDG_RUNTIME_DIR/bus` exists, else `unavailable`. `ask` puts no question and checks `NameHasOwner` then `ListActivatableNames` for
    `org.freedesktop.Notifications`, answering `given` or `unavailable` with the reason in `lastProblem`.
  - `show` fetches `GetCapabilities` once per server owner and sends `Notify` with `app_name` = `appName`, `replaces_id` = the server's
    `uint32` id for an id already shown (else `0`), `app_icon` empty, `summary` = `title`, `body` escaped (`&`, `<`, `>`) when
    `GetCapabilities` includes `body-markup`, plain when it includes `body` without `body-markup`, and empty when it lacks `body` (or
    `body` is null), action `default` (`['default', '']`) when `GetCapabilities` includes `actions`, hints `desktop-entry` = `appId`
    when given and `suppress-sound` = `true` when `silent`, and `expire_timeout` `-1`. Shows run one after another; a `withdraw` or
    `dispose` while one is under way closes the notice when `Notify` returns and returns `false`.
  - Servers differ in which capabilities they report (`body`, `body-markup`, `actions`), whether `Notify` with `replaces_id` reuses the
    previous `uint32` id or allocates a new one, whether `ActivationToken` is emitted before `ActionInvoked`, and whether the daemon
    restarts; on `NameOwnerChanged` for `org.freedesktop.Notifications`, tracked server ids and cached capabilities are dropped.
  - `ActionInvoked` for an active notice brings the main window (the view chosen by `mainViewWindow`, matched against `FlView` inside
    `gtk_window_list_toplevels` over GTK 3 `dart:ffi`) forward with `gtk_window_present_with_time`, on X11 with the X server's own time
    (`gdk_x11_get_server_time`: with none GNOME leaves the window behind and says it "is ready") (calling
    `gdk_wayland_display_set_startup_notification_id` first when the symbol is present, the display is Wayland, and an
    `ActivationToken` arrived), then emits the id on `opened` once, then calls `CloseNotification` (with `noAutoStart`). If the
    window cannot be brought forward (Dart kept off GTK's thread by the runner is one case), the id is still given. `NotificationClosed` forgets the notice; signals for unknown, closed,
    replaced, or pre-restart ids are ignored.
  - `withdraw` and `dispose` send `CloseNotification` (with `noAutoStart`), and `dispose` closes the D-Bus connection after any
    in-flight show and close finish. `forget` does nothing on Linux. Bus and method errors never throw (`show` returns `false` with
    `lastProblem`), and calls time out after 5 seconds. A server that refuses one notice, such as one of too many, leaves `leave` as it
    was. A null character in the words is sent as U+FFFD: a D-Bus string cannot hold it.
- **The words are the app's.** A lock screen shows them to whoever passes, so a title and a body hold no path, command or content nobody
  asked to show.
- **Replacing.** A browser may tell a notice closed when another with the same tag replaces it; that one is not the one shown now and
  forgets nothing of the new one. A click on a notice that was replaced does nothing.
- **`NotifyWhenAway`** shows only while `attended` is false, so a notice is shown for a page behind another tab or a minimized one, and
  never for one the person is in or for an undocked window that has the focus. When `attended` turns true it withdraws what it showed. An
  `attended` that turns true while `show` is still under way leaves nothing on the screen (`show` answers false and withdraws). After
  `dispose` it shows nothing and no listener is left. It listens to `attended` from its first `show`.
- Not in it: push from a server, scheduled notices, buttons in a notice, a badge on the app's icon, sounds of the app's own.
  Android and iOS answer `unavailable` for now.
- Measured with `tool/browser_test/notify.mjs` (the test app opened with `?notify`; 16 cases) in Chrome 159, Edge 159 and Firefox 162.0,
  headless, each in a profile of the run's own with the permission set through the browser's driver: nothing before first use; the
  question put in the click and not outside one; refused, not asked and given; a real `Notification` with the words, the tag and
  `silent`; shown only while the page is behind another tab and withdrawn when it is in front; an undocked window in front counts; the
  click; replacing and withdrawing; dispose; the permission changed in the settings while the page is open; a frame, a page that is not
  secure (served on the machine's own address), no `Notification` and a throwing constructor. The click on a notice is an event the test
  makes on the real object (a click on a toast needs the operating system), and so is the `close` of a replaced one; every other call
  is the page's own. A headless browser keeps a window it opened focused behind another tab, so that case ends the window by closing it.
  Not measured: what is drawn on a desktop (headless shows nothing), Safari, a browser on a phone, a real person's prompt.
- Measured on Windows 11 (Arm64): `tool/desktop_test/notify.ps1` runs the app with the runner's main window and with one made in Dart
  (a runner with no view), 27 checks each, exit code 0: leave and ask write nothing, the first show registers the id, Windows' history
  (`GetHistoryWithId`) holds the toast, the same id replaces it, text of any kind is shown, withdraw and dispose take each away, a click
  while the main window is minimized gives the id once with the window restored, a notifier made in `main()` before the first window is
  `given` once it is there, the app started again from itself with `CANEY_TOAST_HANDLER` inherited shows and withdraws a notice and ends
  with exit code 0 (`0xC0000005` when the variable is read whoever wrote it), the toast that child left is still in the history after it
  ended, `forget` releases its `ToastNotifier` and a live notifier registers the id again after it, and `forget` leaves neither key.
  `restart.ps1`, with either main window (`-DartMainWindow`), leaves a toast shown across three hot restarts and clicks the earlier
  isolates' toasts after them (25 checks, exit code 0; with the takeover left out those clicks answer no `S_OK`). The click was made as
  Windows makes it, through the delegate's proxy from a helper isolate in the MTA with the real toast as sender: the session was locked
  (`SHQueryUserNotificationState` 1), when Windows draws no banner; `notify.ps1` invokes the banner through UI Automation when it is
  drawn. Not measured: a person's click, the thread Windows raises `Activated` on, the foreground after a click, a click on a toast
  whose app has ended (it needs the notification centre opened, and the session was locked), x64 Windows.
- Tested on macOS 15.7.7 (x86_64, a virtual machine with no Metal), Xcode 16.4. `test/notify_macos_test.dart` (28 cases, on any
  platform): the rules over a stand-in centre, and the channel. `tool/desktop_test/macos_native` (32 checks of `CaneyNotices.swift`
  beside the drop view's, no Flutter): over a stand-in centre (`CentreStandIn.swift`) that answers from a thread of its own and calls
  caney's delegate as the centre does, with notifications and responses made by UserNotifications' own constructors: nothing before
  the first use, the settings read again as the app becomes active, the question only while not determined, an error of it and a refusal with an error, the
  request's identifier, words and sound, replacing, removing pending and delivered, `forget` leaving the app's own requests, the
  delegate that was there kept and given what is not caney's, presenting while active, a click sent once on the main thread, a
  dismissal and another app's notice not sent, a window miniaturized and one behind another brought forward, nothing sent after
  termination, and a process with no bundle answered `unavailable` without ending. The test app over the Metal stand-in, both windows
  open, through the real plug-in and channel over the stand-in centre (`check_macos.sh`, 20 checks in each of 5 runs): nothing before
  first use, `leave` `notAsked` before the answer, a show before `ask` false, one question, the app's delegate kept until caney's
  first show and given its own notice, presented while active, a click while the main window is miniaturized and the second in front
  and one while the second is in front (after each the main window is key and main, not miniaturized, the second not key; the id given
  once), a dismissal, withdraw, a change of the settings read as the app became active, dispose, and a quit with a notice shown (exit
  code 0). `restart_macos.sh` (4 checks after three hot restarts): a click on a notice of an earlier isolate gives nothing, and one
  shown after the restarts gives its id once. `check_macos.sh --centre` only reads the real centre: before anybody was asked,
  `getNotificationSettings` of the ad-hoc signed test app answered not determined (status 0, alerts 0, style 0): `notAsked`.
  With a person at the screen (`check_macos.sh --ask`, 19 checks, once, the clicks made with the virtual machine's own mouse): macOS put its
  question for the ad-hoc signed app, and after Allow `ask` gave `given`, as a later start of the app read it. Three notices were clicked:
  one in Notification Center while the app was in front, and two banners through `NotifyWhenAway` while the app was hidden, and while it was
  hidden with its window in the Dock. Each gave its id once and left the main window in front with the focus. A second notice of an id was
  one notice, and `withdraw` and `forget` left none in the centre.
  Not seen: a refusal by a person, a click that starts the app, an app signed with a developer identity or sandboxed, Apple silicon, a
  newer macOS, and the stock runner's main window.
- Measured on Linux (WSL `FedoraLinux-44`, Arm64): `test/notify_linux_test.dart` (rules over a stand-in, run on Windows and WSL Linux) and
  `tool/desktop_test/notify_linux_bus_test.dart` (6 cases, run 5 times consecutively) inside a private `dbus-run-session`
  (`tool/desktop_test/dbus_session.conf`) against a stand-in `org.freedesktop.Notifications` server
  (`tool/desktop_test/notify_linux_server.dart`): nothing on the bus before first use, no server, `$XDG_RUNTIME_DIR/bus`, `show`,
  `replaces_id`, `withdraw`, `ActionInvoked`, `ActivationToken`, `NotificationClosed`, `dispose`, minimal-capabilities server, server
  restart (`NameOwnerChanged`), and unanswered call timeout.
- Seen in real GTK windows with `tool/desktop_test/check_linux.sh` (same WSL, a headless sway 1.11 with Xwayland, a private
  `dbus-run-session` and the stand-in server, `tool/desktop_test/notify_linux_serve.dart`), the test app on Wayland and on X11, with the
  runner's main window and with one made in Dart: a notice shown, another program's window put over the main one with the focus, and
  `ActionInvoked` sent by the server. The id is given once, the app goes on and the notice is closed. On Wayland the server sent the
  compositor's own `xdg_activation_v1` token (asked by a GTK program in a click) as `ActivationToken`, and the main window came forward
  with the focus; with no token it stayed behind and the other window kept the focus. On X11 it came forward with the focus without one.
  The sway of the check focuses a window that asks to be activated (`focus_on_window_activation focus`; sway's own default only marks
  it urgent), so whether a desktop brings it forward is the desktop's rule.
- Seen on GNOME 40 (Rocky 9.8, x86-64, a virtual machine), whose shell is the notification server, with a pointer and keys made by a
  program: on X11 (`tool/desktop_test/check_gnome.sh`) a click on the banner gave the id and brought the main window forward with the
  focus. On Wayland it gave the id, but this GNOME sends no `ActivationToken`, so the window stayed behind and GNOME said it "is ready".
  On both, files dragged and copied from GNOME's file manager reached both windows. Not seen: KDE, a newer GNOME, a person's click.

## Playback

`package:caney/playback.dart` (also in `caney.dart`): where a player's picture shows, in whichever window. The app owns the player (its
address, sound, position, bars, captions); caney owns only where the picture is, and picks no player package.

```dart
sealed class PlayerPicture {}
final class ElementPicture extends PlayerPicture { const ElementPicture(Object element); }    // a web.HTMLMediaElement of the page's document
final class TexturePicture extends PlayerPicture { const TexturePicture(ValueListenable<TextureFrame?> frame); }
final class TextureFrame { const TextureFrame({required int id, required Size size, int quarterTurns = 0}); }   // == by all three

typedef PictureResume = Future<void> Function(PictureRestart restart);
final class PictureHost {                         // one per player, held as long as the player
  PictureHost(PlayerPicture picture, {PictureResume? resume});
  ValueListenable<PictureMove> get move;          // what showing it in another window does now
  void dispose();                                 // twice does nothing
}
class PictureSurface extends StatefulWidget {
  const PictureSurface({required PictureHost? host, BoxFit fit = BoxFit.contain, bool takesPointer = false, Widget? placeholder});
}
final class PictureRestart { const PictureRestart({required Duration at, required bool playing}); }   // == by both
enum PictureMove { continuous, restarts }
```

- **A texture shows in every surface at once,** in every view of the engine: a `Texture` in the `fit`, turned clockwise by `quarterTurns`
  (the fit keeps the turned aspect), what lies past the box cut. Null shows the placeholder. Nothing is kept by id: id, size and turns may
  change while it plays. `move` is always `continuous`.
- **An element is in one place:** the newest `PictureSurface` of its host that is in the tree with its tickers on (a `KeptAlive` that hides
  one, a closed shell panel, turns them off) shows it; an older one shows its placeholder and has it again when the newer goes or hides. A
  surface moved with a `GlobalKey` (a shell panel out to a window) keeps its place in that order. The rebuild that follows a change made
  while another surface leaves the tree waits for the end of that frame.
- **With no surface the element waits in the page,** in a holder of the page's own document (`data-caney="picture-holder"`): 1 by 1 pixel at
  opacity 0, `aria-hidden`, `inert`, no pointer, not `display:none`. It plays on there, sound and captured stream alike. The host takes the
  element into the holder when it is made.
- **In the page's own document** the element itself is put in the surface's `<div>` (each surface's platform view is a `<div>` of its own;
  the element is never a platform view's own node), with `display:block`, `width` and `height` 100%, `object-fit` and `pointer-events` set
  inline over the app's own styles.
- **In another window,** by what the browser does to an element another document adopts, asked once per page: a silent WAV of 64 samples
  made in memory is loaded into an `<audio>` and adopted by an inert document; a browser that sets its `readyState` back to `HAVE_NOTHING`
  there reloads on a move (Chrome 159, Edge 159), one that keeps it does not (Firefox 162). Until it answers (a few milliseconds) the element
  waits in the holder.
  - Where a move would reload and the element can be captured: it stays in the page and the window's surface shows `captureStream()` in a
    `<video>` of the window's own document, made once the `<div>` is there, `muted` always (the sound is heard once, from the element),
    `data-caney="picture-copy"`. One stream per host, made when a window first shows the element and stopped by `dispose`, not when the
    window closes; nothing of the app's player is stopped. Chrome 159 and Edge 159 give every stream ever captured from an element new live
    tracks at each new source, so a stream caney is done with has them stopped as they come. A captured stream gains tracks as the source changes and Chrome 159 keeps the old ones `live` beside them with
    no frames, so the copy shows the stream's newest video track, given again on `addtrack`, `removetrack` and `loadedmetadata`.
  - Where a move does not reload (Firefox), and where there is no `captureStream`: the element itself moves into the window's document and
    back. `move` stays `continuous`.
  - Where a move would reload and `captureStream()` throws (protected content, a cross-origin source without CORS): the element is moved and
    the browser loads it again from the start. `move` is `restarts` for it. Capability is asked again by calling `captureStream()` (and
    stopping what it gives) at `loadedmetadata`, `encrypted`, and an `emptied` that is not a reload of caney's own move. Before such a move
    caney notes `currentTime` and `!paused`; a move is taken to have reloaded the element when its `readyState` drops from `HAVE_METADATA`
    or more to `HAVE_NOTHING` in the move itself. At the next `loadedmetadata` or `error`, once a move, `resume` is called with them: the
    app seeks, plays, or sets a new address (one with a ticket may have run out). When the app gave the element another source before then
    (its `currentSrc` is another), the noted place is dropped and nothing is called. With no `resume`, caney seeks and plays (only when it was
    playing) once metadata has arrived, and does nothing on an error. An error `resume` throws goes to `FlutterError.reportError`.
- **A window that closes,** by the person or the app: the window's own `pagehide` takes the element back into the page's holder before
  its document goes (and the surface's going would too); a document that said `pagehide`, or whose window is closed, is never used again.
  In Firefox the element plays on through it.
- **Fit:** `object-fit` for `contain`, `cover`, `fill`, `none` and `scaleDown` (`scale-down`); `fitWidth` and `fitHeight` are `contain` or
  `cover`, whichever matches the width or the height for `videoWidth` and `videoHeight` and the surface's size, taken again at the
  element's `resize`; `contain` until the size is known.
- **Pointer:** with `takesPointer` false the `<div>` and the video have `pointer-events:none` and the platform view is transparent to Flutter's
  hit test: Flutter widgets drawn over the picture and a gesture detector around the surface get every tap. True gives the element the
  pointer (`pointer-events:auto`, an opaque platform view).
- **`dispose`** takes the element out of caney's nodes, back before the node it was before in its first parent when that is still in a
  document (else out of any document, where a browser pauses it), and gives it back the `style` attribute it had, or none. Every surface
  shows its placeholder. A null host shows the placeholder too.
- **Off the web** an `ElementPicture` shows the placeholder and `move` is `continuous`. No file a desktop build reaches imports
  `package:web` (`test/playback_test.dart`).
- **Captions** of a `<track>` are drawn over the element by the browser and are not in its frames: in headless Chrome 159 a showing cue's
  text was on the page's screenshot and in neither the element's frames drawn on a canvas nor the frames of a copy of its captured stream.
  They are the app's to draw over the surface, from the track's cues.
- **Autoplay.** A `play()` is the browser's to allow in the document the element is in: Firefox 162 refused one made from the page's click
  for an element moved to a window's document (a click in that window is allowed), and an element Chromium reloaded in a window may be
  refused a `play()` the window's document has no click for.
- **Cost.** From the first window that shows a copy until `dispose`, Chromium copies every frame into the captured stream. In headless Chrome 159 and Edge 159, for a film drawn
  at 60 frames a second, the copy in the window presented 49.5 to 53.5 frames a second and the element in the page 40.5 to 48 (counted with
  `requestVideoFrameCallback` over 2 s); headless presents frames at its own pace, so this says nothing of a screen's.
- **An hour of it.** An H.264 and AAC film in 6 s segments, fed through Media Source, its size changing each minute, with its captured
  stream in a muted `<video>` of a pop-up (a page of plain JavaScript, not caney's widgets): over 63 minutes in headless Chrome 159 and
  Edge 159 the pop-up's picture was behind the sound by 3 to 49 ms (each minute's median), no more at the end than at the start, with no
  frame dropped and no pause.
- Measured with `tool/browser_test/playback.mjs` (the test app opened with `?playback`; 15 cases) in Chrome 159, Edge 159 and Firefox 162.0,
  headless, twice each, all passing: the element plays in the page's surface; goes on in the holder with no surface; is shown in a pop-up
  while it plays on (two pixels of the window's own `<video>`, 400 ms apart, are the film's saturated colours and differ; the copy is muted,
  or the element itself in Firefox) while the page's surface shows its placeholder; comes back to the page's surface, clock gone on and
  not paused, when the app closes the window and when the driver does; a paused film stays paused, clock unmoved, through all of that; two
  surfaces in one page; the shell's panel out to a window and back by its own buttons, with the picture shown there and back; a source
  changed from Media Source to a file while the window shows it; sources changed again and again with no captured stream but the one shown
  left live, and none after `dispose`; Media Source in `sequence` mode, fed pieces of about a second (Firefox
  162 buffered only the first second or two of a whole 6 s recording appended at once), as well as a file; a file from a second local
  server without CORS: `restarts` and `resume` once a move (into the window and back) with the place and playing, and never the place of a film the app replaced meanwhile, in Chromium, and
  `continuous` with no `resume` in Firefox; a tap on a Flutter button over the picture in the page and in the window, a tap around the
  surface, and no pointer for the element unless `takesPointer`; `dispose` giving back the style and the place; no console error. The film is
  recorded in the page (a canvas and a tone through `MediaRecorder`); clicks are the browser's own pointer input; the window is opened and
  closed by the page's code from a user gesture of the driver, or by the driver; the pixels are drawn on a canvas of the window. With the
  probe planted to answer "no reload" in Chrome, 10 of the first 14 fail. Not measured: Safari (it has no `captureStream`, so its element would
  move, as Firefox's), protected content, a real screen and its frame rate, a player package's own HLS, `resume` left out (the default seek and play), and a person's click.

## A link between two instances

`package:caney/instance_link.dart` (also in `caney.dart`): named streams, calls, one owner's state followed by the other end, and a
hand-over, between two running instances of an app that share no memory (two tabs, a browser's side panel and a tab, two computers), over a
two-way channel of bytes the app gives. **Not for a child window**, which shares its page's state and never uses this. **Nobody is proved by
it**: caney finds no instance, says nobody may reach whom and encrypts nothing; the channel was admitted before it is given (one browser and
origin, a cabuya link's own proof, a gateway's sign-in). **Not for handing over what may exist only once** (a run, an account, a lock): there
the store's own lease decides, and a hand-over only says where to look.

```dart
abstract interface class LinkChannel {            // whole messages, in order
  Stream<Uint8List> get incoming;                 // done when the channel ended, from either side; a message before a listener waits
  Future<void> send(Uint8List bytes);             // StreamEnded once it has ended
  Future<void> close();
}
LinkChannel pageChannel(String name);             // the web: two pages of one browser and origin (BroadcastChannel); UnsupportedError elsewhere
LinkChannel streamChannel(MuxStream stream);      // one stream of a cabuya link that exists, or one a gateway joined
(LinkChannel, LinkChannel) memoryChannels();      // tests

final class InstanceInfo { const InstanceInfo({required String id, required String name}); }   // given by the app; value equality
enum LinkSide { first, second }                   // who made the channel's name or opened the stream, and the other

final class InstanceLink {
  static Future<InstanceLink> connect(LinkChannel channel, {required InstanceInfo me, required LinkSide side,
      Duration timeout = const Duration(seconds: 10)});
  final InstanceInfo peer;                        // what the other end says of itself
  Future<MuxStream> open(String protocol, [Uint8List? metadata]);
  Future<MuxStream?> accept();                    // null when the link has ended
  Future<String> get ended;                       // why: closed, ended, failed, silent, protocol
  Future<void> close();

  static const maxHandOver = 64 * 1024;           // bytes of `what`
  Future<HandOverResult> handOver(String id, String kind, Uint8List what, {Duration timeout = const Duration(seconds: 60)});
  Future<HandOverFate> fateOf(String id);         // on a later link, after HandOverUnknown
  Stream<HandOverOffer> get offers;               // with no listener every offer is refused
}
sealed class HandOverResult {}                    // HandOverTaken(), HandOverRefused(why), HandOverWithdrawn(), HandOverUnknown()
enum HandOverFate { taken, notTaken, forgotten }
final class HandOverOffer { final String id, kind; final Uint8List what; final InstanceInfo from;
  Future<bool> take(Future<void> Function() start); void refuse([String why = 'Not taken.']); }

// each over one stream of an InstanceLink
abstract final class CallStream { static Future<R> call<Q, R>(InstanceLink link, String protocol, Q request, {...}); static Future<void> serve<Q, R>(MuxStream stream, {...}); }
final class CallFailure; final class StateCodec<S, U>; final class StatePublisher<S, U>; final class StateStream<S, U>;   // StateEvent: StateSnapshot, StateUpdate
```

- **The wire is cabuya's** (`Mux`, exported here: `MuxStream`, `StreamEnded`, `CloseReason`). caney adds no format of its own: who is there
  and a hand-over are streams with a protocol name, messages of the app's bytes in a fixed order, one-byte answers, and how the stream ends.
  The app's data goes through the app's codec.
- **`connect`** sends `me` and completes when the other end has said who it is: an id of 1 to 256 bytes of UTF-8 and a name of at most 256
  (an `ArgumentError` here, `StreamEnded` `broken` from the other end). No answer within `timeout` is a `TimeoutException` and the channel is
  closed; a channel that ends first is its `StreamEnded` (`refused` from a page channel that has two ends already, else `link-lost`).
- **Streams.** Protocols that begin with `caney/` are caney's own: `open` refuses one with an `ArgumentError`, `accept` never gives one. When
  the link ends every stream's reader sees `StreamEnded` `link-lost`. `ended` says why: `closed` (this end), `ended` (the other end closed, or
  its page went), `failed` (the channel failed), `silent` (nothing heard for the heartbeat's time), `protocol`.
- **An end that goes and comes back is a new link.** Nothing is replayed; state starts again from a snapshot.
- **State has one owner at a time**, the end with the `StatePublisher`; the other follows and asks for a change by a call. Two owners, merging
  and taking over the ownership are not in it.
- **A hand-over lets go last**, in three steps. The receiver gets ready (loads, connects, signs the person in) and calls `take(start)`: *ready*.
  The sender, if it still waits, answers *go* and withdraws no more. Only then `start` runs, and when it completes the receiver says *have*:
  the sender gets `HandOverTaken` and lets go. The link ending before *go* arrives: `take` is false and `start` does not run; the sender gets
  `HandOverUnknown` and keeps it. After *go* and before *have*: both may have it for a while; the sender gets `HandOverUnknown`, and
  `take` is true once `start` completes, which goes on. Never neither.
- **The timeout** runs until *ready*; then the offer is withdrawn (`HandOverWithdrawn`) and a `take` that comes later is false. After *go*
  the sender waits for *have* or the end of the link, however long `start` takes. A `start` that throws is a refusal (`HandOverRefused`,
  words of caney's, not the error's), the sender keeps it, and `take` throws the error. `refuse(why)` gives the sender `why` (cabuya's
  close text, at most 256 bytes); no listener on `offers` refuses. Listen as soon as `connect` has answered, before anything else is awaited:
  what the other end offered at once has waited until then, and no longer.
- **A hand-over has an id of its own** (1 to 256 bytes; make it random). The receiver remembers, in memory and by its own `me.id`, the last
  256 ids it took or did not take. The same id offered again is the same hand-over: one taken is answered taken without a second offer, one
  open (on this link or another) is waited for and then answered so, and one not taken is offered again. A second `handOver` of an id under
  way on the same link answers what the first does. After `HandOverUnknown` the sender asks `fateOf(id)` on the next link: `taken`,
  `notTaken`, or `forgotten` (a page loaded again, or older than the last 256); an offer still open there, or a `start` still running, is
  waited for.
- **`what` is small** (1 byte to `maxHandOver`; more is an `ArgumentError` here and refused there): an id and a little state, since one large
  message holds up all behind it. Anything big goes in streams of the same link that `what` names: `open` and `accept` work before, during and
  after an offer, and the receiver reads them before it calls `take` (5 MB in a test).
- **What arrives is data**: an offer is taken by the app's rule or the person's, never by caney. Only for what a person looks at (a page, a
  draft): twice is a nuisance, gone would be a loss.
- **`pageChannel(name)`**: one instance opens the other and gives it the name, a random one, in its address; no discovery. The end that made
  the name is `LinkSide.first`. Any page of that origin that knows the name could join: whoever joins first wins, and `connect` refuses a
  third (`StreamEnded` `refused`). A second secret between the two would add nothing: pages of one origin read each other's storage already.
  A page whose end goes (`pagehide`, which a page put in the back/forward cache says too, or `freeze`) ends the link at the other end at once
  (16 to 148 ms measured); a channel made after the page's `pagehide` ends at once and one that lived through the back/forward cache ends as
  the page comes back, so a page back from the cache links again as a new link. **An end that dies without a word (a crashed page) is seen by
  the link's heartbeat**: a ping every 5 seconds, and after 2 minutes of silence the link ends as `silent`; it is that long because a page
  hidden for minutes may have its timers run once a minute. Two ends that both say `first` never link (`connect` times out).
- **`streamChannel(stream)`** carries the whole link in one stream, so who may reach whom was decided once, when that stream opened. It reads the
  stream all the time, so a slow reader inside holds only its own stream's credit: each stream inside has a window of 256 KB, and the outer
  stream's own window must be larger (an `ArgumentError` otherwise). Credit is counted twice; the outer stream's wins. No heartbeat inside:
  the outer link has its own.
- A channel of the app's own gets cabuya's default limits and no heartbeat.
- Tests: `flutter test test/instance_link_test.dart test/hand_over_test.dart test/link_calls_test.dart test/stream_channel_test.dart`. The
  hand-over's are over a wire that holds chosen frames, so the link is cut exactly before *ready*, between *ready* and *go*, between *go* and
  *have*, while `start` runs and after *have*.
- Measured with `tool/browser_test/instance_link.mjs` (the test app opened with `?link`; 9 cases) in Chrome 159, Edge 159 and Firefox 162.0,
  headless, twice each, all passing: two tabs linked, told who the other is; a call each way; state followed; a hand-over taken with its start
  run once and its fate `taken`; a third tab refused while the two stay linked; a tab gone to another address ends the link at the other end,
  and back (loaded again, and from the back/forward cache) links again with calls both ways; the receiving tab closed while `start` runs
  gives the sender `HandOverUnknown`; the sending tab closed then leaves the receiver with it taken. The tabs, their closing, navigation and
  history are the browser's; calls and hand-overs are the page's code asked by the script, with no click. Not measured: Safari, a crashed
  page (the heartbeat's 2 minutes), a page frozen by the browser.
- Also measured there, not passed or failed: a page of `localhost` framed in a page of `127.0.0.1` (another site) does not reach a tab of its
  own origin over `BroadcastChannel` in any of the three, where the same page framed in a page of its own site does. In headless Chrome 159, with
  an unpacked extension of the test's own (`Extensions.loadUnpacked` over `--remote-debugging-pipe` with
  `--enable-unsafe-extension-debugging`; Chrome 159 loads none from `--load-extension`), a full page of the extension reaches its side panel's
  page (`chrome.sidePanel.open`), its popup page (`chrome.action.openPopup`) and that page opened as a tab. In headless the panel and the popup
  are targets of type `page`; whether they are drawn as a side panel and a popup was not seen.

## The web

- Start the engine in multi-view mode with `tool/web/caney_bootstrap.js` (loaded before `flutter_bootstrap.js` in `index.html`;
  copied with `dart run caney:web`) and call `caneyStart(options)` from `flutter_bootstrap.js`. It defines `window.caneyStart`
  alone and sets `window.caneyMultiView`, `caneyApp` (the engine's `FlutterApp`), `caneyMainView` and `caneyViewsReason` (`views`,
  `engine`, `frame`, `app`, or another reason from `viewsReason`). `caneyStart(options)` takes optional fields and returns a promise (below); an unknown
  option rejects it with an `Error` naming the option:
  - `viewsReason: () => string | null`: asked before caney's own checks; a reason means no views, null leaves the decision to them.
    `?caney_windows=views` does not pass over it.
  - `config: { ... }`: what the engine's loader and `initializeEngine` take (`canvasKitBaseUrl`, `fontFallbackBaseUrl`, ...), over
    what caney sets itself.
  - `engineFiles: "build" | "cdn"`: where the engine's own files come from, `"build"` by default (see Engine files); another value is an
    `Error` naming it. `config` goes over either.
  - `engines: [...]`: the engines to start views in, replacing `measuredEngines` (`["Chromium", "Gecko", "WebKit"]`: Chromium by
    `navigator.userAgentData.brands`, Gecko by `typeof window.mozInnerScreenX === "number" && CSS?.supports?.("-moz-orient", "vertical")`
    — Firefox and other Gecko browsers such as LibreWolf, Waterfox, Zen and Tor Browser; false in Chromium, WebKit/Safari and Firefox on iOS —
    and WebKit by `typeof window.safari === "object" && typeof window.GestureEvent === "function" && typeof window.TouchEvent === "undefined"
    && navigator.maxTouchPoints === 0`: Safari on a Mac; false in Chrome, Edge and Firefox on Windows (measured),
    and an iPhone or iPad browser has `TouchEvent` and touch points, so it should not match: iOS was not measured).
  The promise resolves when the app's view is added and rejects with what failed in the chain `caneyStart` waits on itself: the check of
  the options, the loader, `initializeEngine`, `runApp`, `addView`. It also dispatches `caney-load` with `detail` `failed`, which the splash
  shows, and logs nothing: an app that ignores the promise gets the browser's one report of an unhandled rejection, and one that handles
  it, none. What other scripts do (`error`, `unhandledrejection` on the window) is not the app's and is not watched. A script that fails
  to load never reaches the chain: the loader puts no error handler on its script tag, so a missing `main.dart.js` leaves it unsettled
  (the splash's slow state covers it); a missing CanvasKit file rejects `initializeEngine` and fails the start.
  Without `caneyStart`, in an engine not on the list (a browser on iOS or iPadOS), in a frame, or when `viewsReason` returns a reason, the page is one
  view and `AppWindows.open` returns null (`lastRefusal` `unavailable`). `?caney_windows=views` asks for views in an engine not on
  the list (not in a frame, and not past `viewsReason`).
- `AppWindows.attended` answers for the page and every window it opened, where `document.hasFocus()` answers for one document: read it
  to decide whether to notify the person. A gain of the focus is told at once, a loss 60 ms later, so going from one window of the app to
  another tells nothing. On a desktop it is the app's lifecycle (`resumed`), which the engine keeps for all its windows together (read
  in the engine's source for Windows, not run in an app of two windows on any desktop).
- `AppWindows.webFallback` says why a browser page has no views; null where its windows are views, and off the web. What an app may do:
  - `app`: the app's `viewsReason` refused views on this page (for example `"app"`). Show content inline.
  - `engine`: the browser's engine is not on the list. The app shows content inline, or passes `engines` to `caneyStart` after
    measuring it itself.
  - `frame`: the page is in a frame, where the shims do not apply. Show content inline.
  - `start`: the engine was not started in multi-view mode by `caneyStart`: no `caney_bootstrap.js`, `caneyStart` was not called,
    or an unknown reason. Run `dart run caney:web` and call `caneyStart` from `flutter_bootstrap.js`.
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
  transient user activation in the calling document), and the app's focus: the engine takes the app's lifecycle from the opener window's
  `focus` and `blur` alone, and the framework puts the primary focus away while the app is not resumed, so the opener's `blur` as a
  pop-up is used and its `focus` as the person comes back would leave the pop-up's field without the keyboard until it is clicked again.
  Once a pop-up has been opened, the opener's own `focus` and `blur` are held back, from an app's own listeners on `window` too, and
  one is dispatched there when a window of the app has the focus again (at once) or none has it any more (60 ms after the browser moved
  it): the `lifecycle` shim.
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
- Measured with `tool/browser_test` (Chromium and Firefox headless, Safari headed):
  - Chrome, Edge and Firefox are started muted (`--mute-audio`, `media.volume_scale`), as a headless browser plays through the speakers:
    their sound stream measured 0 while the page's own analyser and media ran as before. Safari has no such setting.
  - Chromium: Chrome 159 and Edge 159 on Windows (`cdp.mjs`: `popup_view.mjs` 40 of 40 measurable (2 need windows that lose and gain the focus, which headless Chromium's do not), `views_reason.mjs` 10 of 10, `first_paint.mjs`
    6 of 6; Chromium 156 on Linux was 37, 6 and 6).
  - Gecko: Firefox 162.0.2 on Windows (`bidi.mjs` over WebDriver BiDi: `popup_view.mjs` 39 of 39 measurable cases pass, 3 IME
    composition cases are not measurable because WebDriver BiDi has no composition command; `views_reason.mjs` 10 of 10; `first_paint.mjs`
    6 of 6).
    A field of one line that gets the focus back after the person was in the other window may have its whole text selected there, so the
    next key replaces it: Flutter's own rule for such a field on the web and the desktop (`EditableText.selectAllOnFocus`), never for a
    field of several lines.
  - WebKit: Safari 18.6 on macOS 15.7 (x86_64, a virtual machine with no Metal), headed, driven through `safaridriver` from a script
    run on the Mac itself (`webdriver.mjs`, `CANEY_DRIVER=webdriver`): `popup_view.mjs` 26 of 26 measurable cases pass, 16 are not
    measurable (3 input method composition, which WebDriver classic has no command for: an Option+E key reaches the page as the plain
    character "´" with no composition event; 12 another device pixel ratio, which cannot be emulated; 1 a pop-up with no click behind
    it, since `window.open` opens a window under automation, on a page with no caney as well); `views_reason.mjs` 8 of 8 measurable
    (2 need a console stream); `first_paint.mjs` 1 of 1 measurable (5 need a preload script or request interception). With one shim left
    out at a time, a case fails without: `keys` (Ctrl+K, Tab, and a copy key the framework handles), `types` (Enter), `selection`
    (the caret after Left), `focus` (typing in a window after the other was used), `visibility` or `frames` (the app's frames with
    the opener minimized: each alone stops them), `lifecycle` (typing in a window with no click after the person was in the other
    window). Without `clipboard` 25 of 25 still pass: Safari does not need that shim. With all left out 16 pass and 9 fail.
    `writeText` works in Safari inside a click; a script's `readText` of text another document wrote waits on a prompt of Safari's own
    that no driver answers (paste keys worked, with text from another program too). Not measured: iOS and iPadOS (every browser there
    is WebKit; an iPhone or iPad has touch events, which the bootstrap's test for Safari requires absent), a real second screen, an
    input method, and Safari outside automation (its own setting for pop-ups).
  - Calls from a click in a view (`tool/browser_test/window_calls.mjs`; Chrome 159, Edge 159 and Firefox 162.0.2, each started with its
    pop-up blocker on: a `window.open` with no click behind it returns null, one in a click on the same document opens a window).
    The three browsers gave the same table. A `window.open`, a link with `target="_blank" rel="noopener"`, a download of a blob link and an
    `<input type="file">` clicked, each made on the page's own window or document and on those of the clicked view's own window:

    | click in a view of | `window.open`: page's / view's | link: page's / view's | download: page's / view's | file chooser: page's / view's |
    | ------------------ | ------------------------------ | --------------------- | ------------------------- | ----------------------------- |
    | the page           | opens / opens                  | opens / opens         | begins / begins           | opens / opens                 |
    | a pop-up           | null / opens                   | nothing / opens       | begins / begins           | does not open / opens         |

    A call that needs a click is the click's document's: the click in a pop-up's view gives its own window the activation, not the
    page's, so `window.open`, a `target="_blank"` link or a file chooser made on the page's own window or document from there is refused.
    Downloads begin either way. Not measured: a real person's blocker settings, a second download in a row (a browser may ask), WebKit.
  A headless Chromium or Firefox reports every window focused and fires no focus event on `bringToFront`, so the focus cases do not show
  whether those need the focus and lifecycle shims, and the tests press the pointer in a window to make it the one in use (Safari ran
  headed: its windows were really activated and deactivated). Reading text copied
  on another site from a pop-up in Firefox was never seen to finish (Firefox asks the person with a prompt of its own, which a headless
  run cannot answer). Also not measured: a headed run of Chromium or Firefox (`document.hasFocus`), IME composition in Firefox and Safari, a real screen of another scale
  (the scale is emulated).

## The page

A page built with caney copies `caney_bootstrap.js`, `caney_splash.css` and `caney_splash.js` into the app's `web/` folder with
`dart run caney:web [--to web]` (`--check` checks them with LF line endings and writes nothing). `flutter_bootstrap.js` stays the
app's own (`{{flutter_js}}`, `{{flutter_build_config}}` and `caneyStart();`), and `index.html` keeps the splash block between its
`<!-- caney splash -->` comments, with the stylesheet `<link>` in the head, `caney_splash.js` and `caney_bootstrap.js` before
`flutter_bootstrap.js` (`tool/web/index.html` is an example).

- **Splash.** The block is in the page's first bytes, so it shows before any script of the build arrives, and `caney_splash.js` removes it
  on `flutter-first-frame` (captured on the `window`, so multi-view mode as well). No inline script, no inline style, no `style=`.
  The mark is the app's: put an `<img>` or an inline `<svg>` in `.caney-splash-mark` (a 72 px slot; an `<svg>` takes `--caney-splash-mark`
  as its fill). Colours are the custom properties `--caney-splash-bg`, `-fg`, `-mark`, `-track`, `-bar`, light and dark by
  `prefers-color-scheme`; set them in the page's own stylesheet to take the app's. `prefers-reduced-motion` stops the animation. The text
  (`<p role="status" aria-live="polite">`) is a live region.
- **Progress.** The hint steps through the stages the loader reports: the app's script has arrived (40%), the engine runs (70%), the app's
  `main()` has run (90%); until the first, the bar sweeps. It is not a fraction of bytes: the loader fetches the main script itself and does
  not report its progress, and a second request for the same file to measure it would download it twice. The bootstrap dispatches
  `caney-load` on the `window` with `detail` `script`, `engine`, `app` or `failed`; the splash's `data-text-script`, `data-text-engine` and
  `data-text-app` attributes are the words shown at each; where a stage has none, the text that is
  there stays, the page's own included if it set another language meanwhile.
- **Slow and failed.** On `failed` the splash sets `data-state="failed"` and shows the words of `data-text-failed` ("The app could not start.")
  in its live region, drops the bar and shows a button with the words of `data-text-reload` ("Reload") that loads the page again; the
  button takes the keyboard's focus only if nothing else of the page has it. When nothing has arrived for `data-slow-seconds` (20 by
  default, 0 for never; each stage the bootstrap reports starts the count again) it sets `data-state="slow"` and shows the words of
  `data-text-slow` ("The app is taking longer than usual to start.") and the same button; the bar stays, and both go, with the stage's
  words back, when the start goes on. Slow is not a failure and stops nothing. `caney_splash.js` makes the button
  (`.caney-splash-reload`); the words are the app's attributes, plain English where it gives none. Measured with
  `tool/browser_test/start_failure.mjs` (16 cases) in Chrome 159, Edge 159 and Firefox 162.0.2: a missing CanvasKit file fails the start
  and the splash says so; a missing or held-back `main.dart.js` is only slow; another script's unhandled rejection or error shows
  nothing. Not measured: WebGL refused, `main()` throwing before the first frame.
- **Engine files.** The bootstrap gives the loader and `initializeEngine` `canvasKitBaseUrl` = `canvaskit/` and `fontFallbackBaseUrl` =
  `assets/fonts/fallback/`, each resolved against `document.baseURI`, so under `<base href="/app/">` they are `/app/canvaskit/` and
  `/app/assets/fonts/fallback/`. Flutter's own CDN defaults (Google's) are opt-in: `caneyStart({ engineFiles: "cdn" })`. `"build"`, or no option, is the build's
  files.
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
- **`viewDocument(context)`.** `package:caney/web.dart` (also in `caney.dart`): `Object? viewDocument(BuildContext context)` (a
  `web.Document` on the web, `Object?` in the shared signature so desktop builds do not import `package:web`). The `ownerDocument`
  of `ui_web.views.getHostElement(View.of(context).viewId)`; null off the web. Listen on the view's own document (for `paste`,
  `keydown` and the like), take it when the widget is mounted, and remove the listener when it goes. What a window's document gives is of that window's own
  classes, so `isA<web.Node>()` is false for it: cast plainly.
- **Content security policy.** `tool/web/content_security_policy.txt` is the policy of the test app, and the test app (`tool/browser_test/first_paint.mjs`)
  is served under `/some/prefix/` with it, with every request outside its origin blocked: it paints its first frame, the browser reports
  no violation and no request leaves the origin. In Chrome 159 and Edge 159:

  ```
  default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; style-src-elem 'self' 'unsafe-inline'; font-src 'self'; connect-src 'self'; img-src 'self' data: blob:; worker-src 'self' blob:; base-uri 'self'; form-action 'none'
  ```

  `wasm-unsafe-eval` is for CanvasKit's WebAssembly; `'unsafe-inline'` for `<style>` elements only, since the engine writes its own
  `<style>` elements into the page (without it the browser refuses them and logs a violation, though the page still paints). Nothing of
  Google's is needed. With `engineFiles: "cdn"` the engine asks `https://www.gstatic.com` (CanvasKit) and `https://fonts.gstatic.com`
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
- A call that needs the person's click (`window.open`, a link with `target="_blank"`, a file chooser) from a view in a browser window is made
  on that view's own window and document (`viewDocument(context)`, its `defaultView`), not on the page's own (`window`, `document`).
- What a window's document gives is of that window's own classes: cast it plainly (`as web.Node`), never `isA<web.Node>()`, which is false for it.
- A paste or a drag target is dispatched on a node of the document it is made in; the opener's `document.activeElement` follows the window focused last (a shim), so a test that dispatches on it may reach a pop-up.
- A window's `builder` runs in the window's own view, below the app's `ViewAnchor`: it sees what is above the app (`AppWindows`),
  not the app's own `MaterialApp` or `WidgetsApp`.
- A message for the person in a window (a snack bar) is shown by a messenger inside that window's builder: the page's `ScaffoldMessenger` shows it
  on the page only.
