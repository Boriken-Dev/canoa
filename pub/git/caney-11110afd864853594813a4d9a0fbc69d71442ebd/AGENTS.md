# caney: API header

The shared Flutter app framework of Boriken Dev: multiple windows, a sign-in screen, the pieces of a shell and files and links from any window, one package. Import `package:caney/caney.dart` (everything),
`package:caney/windows.dart` (the windows alone), `package:caney/sign_in.dart` (the sign-in screen alone), `package:caney/shell.dart` (the shell's pieces alone) or `package:caney/window_files.dart` (files and links alone). Flutter `main` with windowing on; not on pub.dev, depend on a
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
  const ShellLook({required Color rail, bar, selected, onSelected, double iconRailWidth = 56, railWidth = 226, barHeight = 56,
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
  `noticesWaiting(count)`.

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
      bool labelled = false, Widget? head, Widget? foot});
  static Key entryKey(String id);
}
```

- The rail is `ShellLook.iconRailWidth` (56) wide with icons alone, `railWidth` (226) with `labelled`. Icon entries have a tooltip (`AppSection.tooltip`, else the label), labelled ones
  only a `tooltip` given; labelled entries show the label (one line, ellipsis). A heading (`group.label`, upper case, a semantics header) stands where the group changes in the labelled rail; the icon rail has a
  divider there that a screen reader names. Entries with `atFoot` sit below the others, above `foot`. `head` and `foot` are the app's slots.
- A section with `listed: false` has no entry in a `ShellFrame`'s rail, phone bar or More: the app shows it by its id (an address, a button of its own), and no entry
  is selected meanwhile. It is never the section shown for want of another while one is listed. (`SectionRail` itself draws every section it is given.)
- The entries above the foot are one scrolling column, built together, between `head` and the foot, which stay in place: fifty sections in a rail 400 high
  scroll and nothing overflows. The rail needs a bounded height. The selected entry is brought into view when
  it changes, by the least scroll that shows it whole; one in view does not move, and the first entry shows its heading too.
- `badge` draws a count (`99+` above 99, nothing for 0) after the label, or on the icon's top end; the entry's semantics label adds `ShellWords.badge(count)`.
- Keys: Up and Down move between entries, Home and End go to the first and last, Enter and Space choose. Tab stops only on the selected entry (the first
  when none is). A focused entry has a 2 px ring in `LookTokens.accent` while the person uses a keyboard. Each entry is a button with `selected`.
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
  (3 px, accent, while hovered, focused or dragged). `ResizeDivider` reports the distance asked, positive toward the end of the axis (left in right-to-left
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
      double? panelBeside, panelSheet});   // assert: 0 <= phone <= compact <= wide
  PanelPlacement placementFor(double width);   ShellForm formFor(double width);   ShellForm of(BuildContext context);
}
```

- Below `phone`: `phone`; below `compact`: `drawer`; below `wide`: `iconRail`; from `wide`: `labelledRail`. Neighbouring numbers may be equal and that step is
  never answered: 600, 600, 840 gives no drawer, `compact` equal to `wide` no icon rail, a `phone` of 0 no phone bar, a `wide` of
  `double.infinity` icons alone at every width. Numbers that decrease are an assertion.
- `placementFor`: a panel nobody pinned lies beside the main view from `panelBeside` (`wide` when null), is a sheet from `panelSheet` (`compact` when null, never above
  `panelBeside`), and full screen below.

### Layout that is remembered

```dart
abstract interface class LayoutStore { Future<String?> read(); Future<void> write(String text); }
final class MemoryLayoutStore implements LayoutStore { String? kept; }
enum PanelSlot { right, bottom }
enum PanelPlacement { hidden, side, sheet, fullScreen, window }
class ShellLayout extends ChangeNotifier {
  ShellLayout({LayoutStore? store, void Function(Object error, StackTrace stack)? onError});
  Future<void> load();   Future<void> flush();   void reset();
  String? get section;   void select(String id);   void knowSections(List<String> ids, {bool complete = false});
  double? sideWidth(String id);   void setSideWidth(String id, double? width, {bool keep = false});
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
- `reset` puts the arrangement back: side panes shown at their own widths, panels closed, at their own sizes, placed by the width. The section, items and scrolls stay.
- A store that throws is told to `onError` (read or write) and never thrown into a frame; the next change writes again.
- Sections may be unknown when the text is read (a server's list arrives after the first frame). `section` is the remembered one while no list was given or while it is in the
  list; otherwise the first of the list, **without** replacing what is remembered, until `knowSections(ids, complete: true)`: then a remembered section that is not in the list is replaced by
  the first and written. `select` is always remembered.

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
class ShortcutSpec { const ShortcutSpec({required String id, required String what, required String keys});
                     const ShortcutSpec.note({required String id, required String what, required String shown}); }
class ShortcutTable {
  ShortcutTable(Iterable<ShortcutSpec> specs, {Map<String, String> overrides = const {}});
  List<ShortcutSpec> get specs;  List<String> get rejected;
  SingleActivator? activator(String id);  String? keys(String id);  List<({String keys, String what})> get help;
  Map<ShortcutActivator, VoidCallback> bindings(Map<String, VoidCallback> actions, {bool Function(BuildContext focused)? leaveTo});
  static SingleActivator? parse(String text);   static String shown(String text);   // chord text as keys() writes it here
}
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
  context of the widget that has the focus; when it answers true, no shortcut of the table fires and the key goes on to that widget (a terminal that takes `Ctrl+K`).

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
- While a page, a dialog or a menu of the app's navigator covers the frame, its notice is drawn in the root overlay above it, at the same place of the
  window, and can be pressed there.

### Frame and panels

```dart
class ShellFrame extends StatefulWidget {
  const ShellFrame({required List<AppSection> sections, required ShellLayout layout, ShellBreakpoints breakpoints = const ShellBreakpoints(),
      String? section, ValueChanged<String>? onSection,   // given together, or neither
      Widget? topBar, Set<ShellForm> topBarOver = const {}, List<Widget> strips = const [], Widget? railHead, railFoot,
      ShellPanel? right, bottom, Widget? dock, statusBar, ShellNotices? notices, Widget? over,
      ShellFrameController? controller, Widget Function(BuildContext context, Widget child)? wrapWindow,
      int phoneBarCount = 4, double sideWidth = 280, double dividerStep = 16, bool drawerIcons = false});
  static ShellFrameControl of(BuildContext context);   static Rect areaOf(BuildContext context);
  static const Key sideDividerKey;   static Key panelDividerKey(PanelSlot slot);   // for tests: the frame's ResizeDividers
}
class ShellFrameController { ShellFrameControl? get frame; }       // for what is above the frame; null while none is built
abstract interface class ShellFrameControl {
  ShellForm get form;   String? get section;   void select(String id);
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
  `drawerIcons`: where the section has a side pane, the drawer holds the icon rail beside it, and the pane has the whole height.
- **Phone bar.** The first `phoneBarCount` sections (those `atFoot` last) and More, which opens the rest in a sheet as a labelled rail, with groups,
  at-foot entries, `railHead` and `railFoot`; More is selected while the section shown is not in the bar. When the sections fit with one more and the rail
  has no head or foot, there is no More: it would take that section's room.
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
- **A window.** `openWindow` calls `AppWindows.open` in the click itself (`windowTitle`, `windowSize`); when that answers null the panel is pinned `side`.
  While it is out the frame gives its room back; the window has the app's theme, localizations, words and direction, an `Overlay` of its own, under it what `wrapWindow` puts around the panel
  (the app's own inherited widgets, read from the frame's context and asked again when they change), its own `ShellNoticesScope` and `NoticeView`, and a
  button (`ShellWords.panelBack`) that closes it. Closing the window brings the panel back as it was placed before; closing the panel, or an app that
  no longer gives it, closes the window.
  The body goes out and comes back with its `State` (its scroll, what was typed, the focus as the window gives it): it is one widget moved between two views
  of the app. A field of it loses the focus first and is moved one frame later, since its handles and menu belong to the old view; in a browser the autofill forms of
  the page are forgotten then too (`TextInput.finishAutofillContext`), as the engine would give the field back the one in the old window's page. A body that
  holds a platform view was not tried. A panel remembered as `window` opens none at start (a
  browser opens one only in a click): it is shown as the width decides, with the button that sends it out, and the remembered choice stays until the
  person makes another.
- **`over`.** Drawn over all the frame draws, under its sheets and drawer, taking only the pointers its own children take: a panel that floats or docks on
  the left is the app's, there. `ShellFrame.areaOf(context)` is the work area (beside the rail, between the bars) in its coordinates.
- **Remembered.** Only through `layout`, by section; the frame never calls `load` and draws at once, following the layout when it has been read. With
  `section` and `onSection` the app owns the section (from the address, say): the frame shows it, calls `onSection` on a choice, and neither reads nor writes
  `ShellLayout.section`; an unknown one shows the first section.
- **From above.** What is bound around the frame (shortcuts, a menu bar) reaches it through `ShellFrame(controller:)`. At start the frame holds the focus itself, so a
  shortcut bound above it works before any click.
- **Keys.** Back (the key or the gesture) closes the drawer, a sheet or a full-screen panel, then asks a route in the frame (its `PopScope` may refuse), before the app's own routes. Tab runs
  bar, rail, side, main, right, bottom, dock, from the bar at start; Tab stays in a sheet or a full-screen panel. Right to left mirrors the frame.
- **Screen reader.** Every part of the frame is read out in every form; a route pushed in the main view hides that view alone; under a sheet or a full-screen
  panel nothing is; a closed panel is not. The main view is a semantics container of its own, since a route's barrier silences what was painted before it.
  A panel's body forgets its old place in the semantics tree when it moves to another (`test/shell/semantics_test.dart`).
- Words: `more`, `resizeSide`, `resizePanel(title)`, `panelWindow`, `panelBack`, `panelPlace`, `panelPlacement(placement)`, `panelFocus`,
  `panelRestore`, `panelClose`. Goldens: `flutter test test/shell/frame_golden_test.dart --update-goldens` (`test/goldens/shell_*.png`).
- Measured with `tool/browser_test/shell_frame.mjs` (the test app opened with `?shell`; 7 cases) in Chrome 159, Edge 159 and Firefox 162.0 on Windows,
  headless: the panel's button sends it out to a pop-up in the click, the page gives its room back, typing reaches the panel's field in the pop-up,
  the pop-up's own button and the driver closing the pop-up each bring the panel back beside the main view, and typing reaches it there; what was typed goes out and
  comes back with it. Clicks and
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
- **Pastes on Windows.** Ctrl+V and Shift+Insert, while the focus is inside a `FilePasteArea`: the area sees the key on its way up from the
  field, before the app's paste shortcut above it (`WidgetsApp`'s `DefaultTextEditingShortcuts`), and the innermost focused area decides once
  for all. The clipboard gives files (`CF_HDROP`, with paths), else a picture: `PNG`, else `CF_DIBV5`, else `CF_DIB` (1, 4 and 8 bits with a
  palette, 16 and 32 with masks, 24, and one that holds a PNG; run-length and JPEG bitmaps are no picture), as a `WindowFile` named
  `image.png`, `image/png`, with no path; a bitmap is made into a PNG in Dart, in another isolate, when it is read, and its `size` is null.
  With text on the clipboard as well (a non-empty `CF_UNICODETEXT`) the key goes on to the field and the files are given only with
  `alsoWithText`; with files alone they are given and the field gets nothing; with text alone the clipboard is not opened. The clipboard is
  opened only for files or a picture, and always closed; while another program holds it, it is tried 10 times 10 ms apart, then nothing is
  pasted and the key goes on.
- **macOS and Linux** take nothing: `FileDropArea` and `FilePasteArea` draw their child.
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
  drops a file through each window's registered target and pastes in each window: 21 checks, exit code 0. The engine destroys the windows
  made in Dart at a restart and the app opens its second window again at each start. Without any area the same run passes, so Flutter's
  windowing alone survives the restarts. With the finalizer left out the first restart ends the app with `0xC000041D`; with the takeover
  left out a drop after the restarts calls the earlier isolate's target and ends it with `0xC0000005`.
  Not measured: a drag with the mouse (`DoDragDrop` from Explorer), the system clipboard (the process that ran the script could not open
  it, a job object limiting it), a long path in the app (in `flutter test` only), a screen of another scale, and x64 Windows.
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
