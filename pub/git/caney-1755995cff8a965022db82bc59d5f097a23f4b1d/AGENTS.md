# caney: API header

The shared Flutter app framework of Boriken Dev: multiple windows, a sign-in screen and files and links from any window, one package. Import `package:caney/caney.dart` (everything),
`package:caney/windows.dart` (the windows alone), `package:caney/sign_in.dart` (the sign-in screen alone) or `package:caney/window_files.dart` (files and links alone). Flutter `main` with windowing on; not on pub.dev, depend on a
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
- `wrap` and `run` also answer every drag of files over the page and over each browser window of the app, with or without a `FileDropArea` there: see "Files and links".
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
  Future<SignInOffer?> offer();       // null: somebody is signed in already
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

Future<PickAnswer> pickFiles(BuildContext context, {bool multiple = true, List<String> accept = const []});
Future<bool> openLink(BuildContext context, Uri address);            // true: asked for; false: refused, so show the address
Future<bool> openLinkWhen(BuildContext context, Future<Uri> address);  // for an address not known yet at the click
Future<SaveAnswer> saveFile(BuildContext context, {required String name, required Uint8List bytes, String? mimeType, String? folder});
sealed class PickAnswer {}   // PickedFiles(files), PickCancelled(), PickRefused()
sealed class SaveAnswer {}   // Saved(path), SaveCancelled(), SaveRefused()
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
  stays the app's. A paste of files alone is given and cancelled, so nothing goes into the field. A paste that carries text (a non-empty
  `text/plain`) as well is the field's: the text goes in, and the files are given only with `alsoWithText` (cells copied from a spreadsheet carry
  a picture of themselves nobody asked for; a message box may want the picture beside the text). A paste of text alone is left alone.
- **No wait without end.** A browser that refuses a chooser says nothing, so `pickFiles` first asks `navigator.userActivation` whether the click
  still counts and answers `PickRefused` at once when it does not. Called later than the click, each call works while the browser still counts it
  (a few seconds, its own rule) and answers "refused" (`false`, `PickRefused`) once it does not. `pickFiles` builds an `<input type="file">` in
  the view's document with `multiple` and `accept` as given; it answers `PickCancelled` on the input's `cancel` event, on a change with no file, and when the window closes before an answer.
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
  its `size` is read from the file system when the object is made; `mimeType` is null. `accept` is one type group: `.pdf` an extension, `image/*`,
  `audio/*` and `video/*` the media type plus the extensions and type identifier of the wildcard, any other `type/subtype` a media type (which
  Windows and macOS do not filter by). Without `folder`, `saveFile` asks (`SaveCancelled` when the person closes the dialog, `SaveRefused` on a
  platform with no save dialog) and writes where the person chose. With `folder` it saves there without asking, makes the folder if it is not
  there, and never writes over a file that is there: the new one is `name (2).ext`, `name (3).ext`, taken with an exclusive create so that two
  saves at once do not meet; `Saved.path` is where it went. A failed write throws a `FileSystemException`. `openLinkWhen` awaits the address and
  then opens it; a desktop has no pop-up rule. The dialog's owner window and the program that opens an address are the platform's choice.
- **`FileDropArea` does nothing on a desktop, and `FilePasteArea` does nothing there at first.** Measured on Windows 11 (Arm64) with `desktop_drop`
  0.8.4 and Flutter's windowing: the plug-in registers an `IDropTarget` (`RegisterDragDrop`) on the one `FLUTTERVIEW` window its registrar names,
  the first window's. In an app of two windows the second window, its `FLUTTER_HOST_WINDOW` and its `FLUTTERVIEW`, has none, so the system has no
  target to drop on. And the plug-in's one channel carries no view id: a drop on the first window was told to the `DropTarget` widget in the
  second window as well. The drop was made as the system makes it, by calling `IDropTarget`'s `DragEnter`, `DragOver` and `Drop` in the
  process on the interface found as the window's `OleDropTargetInterface` property, with a shell data object that holds a file (a real drag
  with the mouse was not made). So `desktop_drop` is not a dependency, and the area draws its child. `tool/desktop_test/app` is a small
  Windows app of two windows that draws the calls (`flutter build windows` builds it).
- **Cost of the two packages.** Measured on the web test app (`flutter build web --release`): `main.dart.js` 1,842,808 to 1,844,959 bytes
  (+2,151) and the licence list `assets/NOTICES` 1,384,177 to 1,397,543 bytes (+13,166, +249 lines), which now names `cross_file`,
  `plugin_platform_interface` and the `file_selector` and `url_launcher` packages with their platform packages (the app's plug-in registrant
  includes `file_selector_web` and `url_launcher_web` whether or not the app calls them); the licences are the Flutter team's BSD-3-Clause.
  Every app that depends on caney gets them, on every platform.
- **Measured** with `tool/browser_test/window_files.mjs` (66 cases in Chrome 159 and Edge 159; 62 in Firefox 162.0.2, 4 not measurable), each in the page
  and in an undocked window, the app drawn by `tool/browser_test/app` with `?files`. What is the browser's own and what the test makes:
  over the DevTools protocol the drop is the browser's own drag input (`Input.dispatchDragEvent`); over WebDriver BiDi there is none, so the
  test makes `dragenter`, `dragover` and `drop` events with a `DataTransfer` that holds the files, which is weaker (a browser opens nothing for
  such events, so "the file does not open" is read from the events' `defaultPrevented`, and the drop effect from the drag's data). Every paste is an
  event made by the test, and the chooser's cancel over the DevTools protocol is a `cancel` event made by the test. Firefox cancels the input as
  WebDriver takes its dialog, before the driver sets the files, so a chosen file cannot be told from a cancel there: the four "chosen" cases are
  not measurable, and "called later" is measured by the chooser opening. Clicks are the browser's own pointer input. Not measured: a real
  clipboard in Chromium and Firefox (a person's paste of a picture), a real drag from the operating system into Firefox, a page in a frame.
  In Safari 18.6 on macOS 15.7, by hand-written calls to its driver, from the page and from a window: `openLink` and `openLinkWhen` open the
  tab, whose page has no `opener`; a file on the system clipboard pasted with Cmd+V reaches the area, also when the clipboard holds the
  file's name as text beside it, which Safari leaves out of the paste. Not measured there: drops, `pickFiles`, `saveFile`. Not measured in
  Chrome and Firefox on a Mac: whether they give that name as text, which would make it a paste of text and files.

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
  - Chromium: Chrome 159 and Edge 159 on Windows (`cdp.mjs`: `popup_view.mjs` 40 of 40 measurable (2 need windows that lose and gain the focus, which headless Chromium's do not), `views_reason.mjs` 10 of 10, `first_paint.mjs`
    6 of 6; Chromium 156 on Linux was 37, 6 and 6).
  - Gecko: Firefox 162.0.2 on Windows (`bidi.mjs` over WebDriver BiDi: `popup_view.mjs` 39 of 39 measurable cases pass, 3 IME
    composition cases are not measurable because WebDriver BiDi has no composition command; `views_reason.mjs` 10 of 10; `first_paint.mjs`
    6 of 6).
    A field that gets the focus back after the person was in the other window has its whole text selected in Firefox, so the next key
    replaces the text (the case asks only that the key arrives); not fixed.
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
  `data-text-app` attributes are the words shown at each (the block's own text before the first).
- **Slow and failed.** On `failed` the splash sets `data-state="failed"` and shows the words of `data-text-failed` ("The app could not start.")
  in its live region, drops the bar and shows a button with the words of `data-text-reload` ("Reload") that loads the page again; the
  button takes the keyboard's focus only if nothing else of the page has it. When nothing has arrived for `data-slow-seconds` (20 by
  default, 0 for never; each stage the bootstrap reports starts the count again) it sets `data-state="slow"` and shows the words of
  `data-text-slow` ("The app is taking longer than usual to start.") and the same button; the bar stays, and both go, with the stage's
  words back, when the start goes on. Slow is not a failure and stops nothing. `caney_splash.js` makes the button
  (`.caney-splash-reload`); the words are the app's attributes, plain English where it gives none. Measured with
  `tool/browser_test/start_failure.mjs` (15 cases) in Chrome 159, Edge 159 and Firefox 162.0.2: a missing CanvasKit file fails the start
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
