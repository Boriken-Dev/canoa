# caney: API header

The shared Flutter app framework of Boriken Dev: multiple windows now, one package. Import `package:caney/caney.dart` (everything)
or `package:caney/windows.dart` (the same windows, nothing else yet). Flutter `main` with windowing on; not on pub.dev, depend on a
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
