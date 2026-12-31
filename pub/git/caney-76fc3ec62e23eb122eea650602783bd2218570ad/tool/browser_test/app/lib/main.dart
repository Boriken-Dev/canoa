// The page `tool/browser_test/popup_view.mjs` drives (and, with `?calls` in its address, `window_calls.mjs`, which draws buttons that
// open windows, click links, start downloads and open file choosers from the click): two text fields, a counter and two buttons in the page's own view, and the same
// panel in each window the "open" button opens, which is another view of this one app. What the person does in a view (typing,
// composing, keys, focus, close) is read back through `window.probeState()`. With `?files` it draws `files_page.dart`, and with `?shell`
// `shell_page.dart` (a frame whose panel goes out to a window and back, driven by `shell_frame.mjs`), with `?playback`
// `playback_page.dart` (a video's picture in the page, a window and a panel, driven by `playback.mjs`), and with `?notify`
// `notify_page.dart` (buttons that ask for leave and show notices, driven by `notify.mjs`), and with `window.caneyAddressMode` set
// `address_page.dart` (a router over the page's address, driven by `address.mjs`), with `window.caneyScreens` set
// `screens_page.dart` (`ScreenAddress` and `PageStack`, driven by `screens.mjs`), and with `?link` `link_page.dart` (a link to
// another tab over a page channel, driven by `instance_link.mjs`), and with `?fullscreen` `fullscreen_page.dart` (driven by
// `fullscreen.mjs`), and with `?tabs` `tabs_page.dart` (a tab strip and links, driven by `tabs.mjs`), with `?guard` `guard_page.dart` (`close_guard.mjs`), with `?input` `input_page.dart` (`input.mjs`), with `?clipboard` `clipboard_page.dart` (`clipboard.mjs`), with `?places` `places_page.dart` (`places.mjs`), with `?placed` `placed_page.dart` (`placed.mjs`), with `?table` `table_page.dart` (a table, a row of choices and a command to copy, driven by `item_table.mjs`), with `?tree` `tree_page.dart`
// (`item_tree.mjs`), with `?shortcuts` `shortcuts_page.dart` (`shortcuts.mjs`), with `?copy` `copy_page.dart` (`copy.mjs`), with `?secret` `secret_page.dart` (`secret.mjs`), with `?person` `person_page.dart` (`person_here.mjs`), and with `?terminal` `terminal_page.dart` (`terminal.mjs`), a library of its own so that the rest of the page has
// none of a terminal.
//
//   flutter build web --release --no-web-resources-cdn
import 'dart:async';
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:caney/caney.dart';
// ignore: implementation_imports
import 'package:caney/src/windows/web_views.dart' show WindowRatio;
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:web/web.dart' as web;

import 'address_page.dart';
import 'clipboard_page.dart';
import 'copy_page.dart';
import 'files_page.dart';
import 'fullscreen_page.dart';
import 'guard_page.dart';
import 'input_page.dart';
import 'link_page.dart';
import 'notify_page.dart';
import 'person_page.dart';
import 'picture_page.dart';
import 'placed_page.dart';
import 'places_page.dart';
import 'playback_page.dart';
import 'screens_page.dart';
import 'secret_page.dart';
import 'shell_page.dart';
import 'shortcuts_page.dart';
import 'table_page.dart';
import 'tabs_page.dart';
import 'terminal_page.dart' deferred as terminal;
import 'tree_page.dart';

/// One view's widgets, kept by view id so `probeState()` reads them while they are alive.
final class _Probe {
  final a = TextEditingController();
  final b = TextEditingController();
  final c = TextEditingController();
  final aFocus = FocusNode();
  final bFocus = FocusNode();
  final cFocus = FocusNode();
  final aKey = GlobalKey();
  final bKey = GlobalKey();
  final cKey = GlobalKey();
  final openKey = GlobalKey();
  final incKey = GlobalKey();
  final dragKey = GlobalKey();
  final callKeys = {for (final name in _callNames) name: GlobalKey()};
  // Where the pointer went down and was last seen, in the drag area's own logical pixels.
  Offset? dragDown;
  Offset? dragLast;
  int dragEnds = 0;
  double ratio = 0;
  double width = 0;
  int submitted = 0;
  // Of the field that handles its own Enter: what it handled, and what the text input submitted all the same.
  int entered = 0;
  int enteredTwice = 0;
  int pings = 0;
  int pastes = 0;
}

final _probes = <int, _Probe>{};
final shared = ValueNotifier<int>(0);
final inline = ValueNotifier<int>(0);
int _frames = 0;
String _refusal = '';
final _keys = <String>[];
AppWindows? _windows;

/// Each change of [AppWindows.attended], in order.
final _attendedLog = <bool>[];

/// The calls `window_calls.mjs` measures: what to do, and in whose window and document (`main` is the page's own, `view` the one the
/// clicked view is drawn in).
const _callNames = [
  'open_main',
  'open_view',
  'link_main',
  'link_view',
  'download_main',
  'download_view',
  'file_main',
  'file_view',
];
final _callsMode = Uri.base.queryParameters.containsKey('calls');

/// `?tab`: the window the panel opens is a tab, which hides the page.
final _tab = Uri.base.queryParameters.containsKey('tab');
final _calls = <Map<String, Object?>>[];

JSObject get _globals => globalContext;

Map<String, Object?>? _rect(GlobalKey key) {
  final box = key.currentContext?.findRenderObject();
  if (box is! RenderBox || !box.attached) return null;
  final at = box.localToGlobal(Offset.zero);
  return {'x': at.dx, 'y': at.dy, 'w': box.size.width, 'h': box.size.height};
}

String _state() => jsonEncode({
  'frames': _frames,
  'shared': shared.value,
  'keys': _keys,
  'inline': inline.value,
  'refusal': _refusal,
  'calls': _calls,
  'files': filesState(
    (id) => WidgetsBinding.instance.platformDispatcher.view(id: id) != null,
  ),
  'ratioQueries': WindowRatio.page?.queriesHeld,
  'available': _windows?.available,
  'attended': _windows?.attended.value,
  'attendedLog': _attendedLog,
  'fallback': _windows?.webFallback?.name,
  'windows': [
    for (final window in _windows?.windows ?? const <AppWindowHandle>[])
      {'id': window.id, 'title': window.title, 'closed': window.isClosed},
  ],
  'popupViews': [
    for (final view in WidgetsBinding.instance.platformDispatcher.views)
      if (view.viewId != _mainViewId) view.viewId,
  ],
  'views': {
    for (final entry in _probes.entries)
      if (WidgetsBinding.instance.platformDispatcher.view(id: entry.key) !=
          null)
        '${entry.key}': {
          'a': entry.value.a.text,
          'selection': [
            entry.value.a.selection.start,
            entry.value.a.selection.end,
          ],
          'composing': {
            for (final (field, controller) in [
              ('a', entry.value.a),
              ('b', entry.value.b),
            ])
              field: [
                controller.value.composing.start,
                controller.value.composing.end,
              ],
          },
          'b': entry.value.b.text,
          'c': entry.value.c.text,
          'aFocus': entry.value.aFocus.hasFocus,
          'bFocus': entry.value.bFocus.hasFocus,
          'cFocus': entry.value.cFocus.hasFocus,
          'submitted': entry.value.submitted,
          'entered': entry.value.entered,
          'enteredTwice': entry.value.enteredTwice,
          'pings': entry.value.pings,
          'pastes': entry.value.pastes,
          'ratio': entry.value.ratio,
          'width': entry.value.width,
          'drag': {
            'down': _point(entry.value.dragDown),
            'last': _point(entry.value.dragLast),
            'ends': entry.value.dragEnds,
          },
          'rects': {
            'a': _rect(entry.value.aKey),
            'b': _rect(entry.value.bKey),
            'c': _rect(entry.value.cKey),
            'open': _rect(entry.value.openKey),
            'calls': {
              for (final call in entry.value.callKeys.entries)
                call.key: _rect(call.value),
            },
            'inc': _rect(entry.value.incKey),
            'drag': _rect(entry.value.dragKey),
          },
        },
  },
});

List<double>? _point(Offset? at) => at == null ? null : [at.dx, at.dy];

int? get _mainViewId {
  final id = _globals['caneyMainView'];
  return id.isA<JSNumber>() ? (id as JSNumber).toDartInt : null;
}

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  HardwareKeyboard.instance.addHandler((event) {
    _keys.add(
      '${event is KeyDownEvent
          ? 'down'
          : event is KeyUpEvent
          ? 'up'
          : 'repeat'}:${event.logicalKey.keyLabel}',
    );
    if (_keys.length > 40) _keys.removeAt(0);
    return false;
  });
  SchedulerBinding.instance.addPersistentFrameCallback((_) => _frames++);
  installFilesGlobals();
  _globals['probeState'] = (() => _state().toJS).toJS;
  _globals['probeReset'] = (() {
    _keys.clear();
    for (final probe in _probes.values) {
      probe.submitted = 0;
      probe.entered = 0;
      probe.enteredTwice = 0;
      probe.pings = 0;
    }
  }).toJS;
  // What a window closed from the app's own code does, as the page's close button would.
  _globals['probeClose'] = (() {
    for (final window in [...?_windows?.windows]) {
      window.close();
    }
  }).toJS;
  // Opens a window with no click behind it: a browser that blocks pop-ups refuses it, and the content is shown inline.
  _globals['probeOpenWithoutClick'] = (() => _open().toJS).toJS;
  startAddressMode();
  startScreensMode();
  if (linkMode) startLink();
  WindowsHost.run(
    linkMode
        ? linkPage()
        : shortcutsMode
        ? shortcutsPage()
        : inputMode
        ? inputPage()
        : clipboardMode
        ? clipboardPage()
        : placesMode
        ? placesPage()
        : placedMode
        ? placedPage()
        : fullscreenMode
        ? fullscreenPage()
        : screensMode != null
        ? screensPage()
        : addressMode != null
        ? addressPage()
        : playbackMode
        ? playbackPage()
        : guardMode
        ? guardPage()
        : pictureMode
        ? picturePage()
        : tabsMode
        ? tabsPage()
        : secretMode
        ? secretPage()
        : personMode
        ? personPage()
        : tableMode
        ? tablePage()
        : treeMode
        ? treePage()
        : copyMode
        ? copyPage()
        : Uri.base.queryParameters.containsKey('terminal')
        ? const _Late()
        : shellMode
        ? shellPage()
        : const _Panel(),
    places: placesMode
        ? pagePlaces
        : placedMode
        ? pagePlaced
        : null,
  );
}

class _Late extends StatefulWidget {
  const _Late();

  @override
  State<_Late> createState() => _LateState();
}

class _LateState extends State<_Late> {
  final _loaded = terminal.loadLibrary();

  @override
  Widget build(BuildContext context) => FutureBuilder(
    future: _loaded,
    builder: (_, loaded) => loaded.connectionState == ConnectionState.done
        ? terminal.terminalPage()
        : const SizedBox(),
  );
}

/// Opens the panel in a window, or inline when no window opens.
String _open() {
  final windows = _windows!;
  final handle = windows.open(
    WindowRequest(
      kind: 'probe',
      title: 'caney probe window',
      size: filesMode ? const Size(900, 820) : const Size(640, 520),
      placement: _tab ? WindowPlacement.tab : WindowPlacement.auto,
      builder: (_) => const _Panel(),
    ),
  );
  if (handle == null) {
    _refusal = '${windows.lastRefusal?.name}';
    inline.value++;
    return _refusal;
  }
  _refusal = '';
  return 'window';
}

/// One call of `window_calls.mjs`, made in the click that asked: the window or document is the page's own (`_main`) or the one of the
/// view's browser window (`_view`).
void _call(BuildContext context, String name) {
  final own = viewDocument(context) as web.Document;
  final inMain = name.endsWith('_main');
  final web.Document doc = inMain ? web.document : own;
  final web.Window win = inMain ? web.window : own.defaultView!;
  final landing = Uri.base.resolve('landing.html?from=$name').toString();
  Object? result;
  switch (name.substring(0, name.lastIndexOf('_'))) {
    case 'open':
      result = win.open(landing, '_blank') == null ? 'null' : 'window';
    case 'link':
      final a = doc.createElement('a') as web.HTMLAnchorElement
        ..href = landing
        ..target = '_blank'
        ..rel = 'noopener';
      doc.body!.append(a);
      a.click();
      a.remove();
      result = 'clicked';
    case 'download':
      // The blob is made by the window whose document makes the link.
      final JSObject scope = win;
      final blob = (scope['Blob'] as JSFunction).callAsConstructor<JSObject>(
        <JSAny>['caney'.toJS].toJS,
      );
      final url = (scope['URL'] as JSObject)
          .callMethod<JSString>('createObjectURL'.toJS, blob)
          .toDart;
      final a = doc.createElement('a') as web.HTMLAnchorElement
        ..href = url
        ..download = 'caney.txt';
      doc.body!.append(a);
      a.click();
      a.remove();
      result = 'clicked';
    case 'file':
      final input = doc.createElement('input') as web.HTMLInputElement
        ..type = 'file';
      doc.body!.append(input);
      input.click();
      Timer(const Duration(seconds: 5), () => input.remove());
      result = 'clicked';
  }
  _calls.add({'name': name, 'view': View.of(context).viewId, 'result': result});
}

/// The widgets app a view draws: shortcuts, text editing and focus traversal are the framework's, as an app has them.
final class _App extends StatelessWidget {
  const _App({required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) => WidgetsApp(
    color: const Color(0xFF204060),
    debugShowCheckedModeBanner: false,
    pageRouteBuilder: <T>(settings, builder) => PageRouteBuilder<T>(
      settings: settings,
      pageBuilder: (context, _, _) => builder(context),
    ),
    home: child,
  );
}

/// A bar that moves for as long as the view is drawn: the page's frames are counted, and a page that changes nothing draws none.
final class _Spinner extends StatefulWidget {
  const _Spinner();

  @override
  State<_Spinner> createState() => _SpinnerState();
}

final class _SpinnerState extends State<_Spinner>
    with SingleTickerProviderStateMixin {
  late final AnimationController _spin = AnimationController(
    vsync: this,
    duration: const Duration(seconds: 1),
  )..repeat();

  @override
  void dispose() {
    _spin.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AnimatedBuilder(
    animation: _spin,
    builder: (context, _) => Align(
      alignment: Alignment(_spin.value * 2 - 1, 0),
      child: const SizedBox(
        width: 24,
        height: 6,
        child: ColoredBox(color: Color(0xFF204060)),
      ),
    ),
  );
}

/// The copy and paste keys of a field that does both for itself: the field's text goes to the clipboard, or the clipboard's text goes
/// in at the end, and the key is handled.
KeyEventResult _paste(KeyEvent event, TextEditingController controller) {
  final keyboard = HardwareKeyboard.instance;
  if (event is! KeyDownEvent ||
      !(keyboard.isControlPressed || keyboard.isMetaPressed)) {
    return KeyEventResult.ignored;
  }
  if (event.logicalKey == LogicalKeyboardKey.keyC) {
    unawaited(Clipboard.setData(ClipboardData(text: controller.text)));
    return KeyEventResult.handled;
  }
  if (event.logicalKey != LogicalKeyboardKey.keyV) {
    return KeyEventResult.ignored;
  }
  unawaited(
    Clipboard.getData(Clipboard.kTextPlain).then((data) {
      final text = data?.text;
      if (text == null) return;
      final all = controller.text + text;
      controller.value = TextEditingValue(
        text: all,
        selection: TextSelection.collapsed(offset: all.length),
      );
    }),
  );
  return KeyEventResult.handled;
}

final class _PingIntent extends Intent {
  const _PingIntent();
}

final class _PasteListener extends StatefulWidget {
  const _PasteListener({required this.onPaste});

  final VoidCallback onPaste;

  @override
  State<_PasteListener> createState() => _PasteListenerState();
}

final class _PasteListenerState extends State<_PasteListener> {
  web.Document? _document;
  JSFunction? _listener;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_document != null) return;
    final doc = viewDocument(context) as web.Document?;
    if (doc == null) return;
    _document = doc;
    _listener = ((web.Event _) => widget.onPaste()).toJS;
    doc.addEventListener('paste', _listener);
  }

  @override
  void dispose() {
    if (_document != null && _listener != null) {
      _document!.removeEventListener('paste', _listener);
    }
    _document = null;
    _listener = null;
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => const SizedBox.shrink();
}

final class _Panel extends StatefulWidget {
  const _Panel();

  @override
  State<_Panel> createState() => _PanelState();
}

final class _PanelState extends State<_Panel> {
  int? _id;
  _Probe? _probe;

  @override
  Widget build(BuildContext context) {
    final id = View.of(context).viewId;
    if (_id != id) {
      _id = id;
      _probe = _probes.putIfAbsent(id, _Probe.new);
    }
    if (_windows == null) {
      final attended = AppWindows.of(context).attended;
      attended.addListener(() => _attendedLog.add(attended.value));
    }
    _windows = AppWindows.of(context);
    return _App(child: Builder(builder: (context) => _body(context, _probe!)));
  }

  Widget _body(BuildContext context, _Probe probe) {
    final media = MediaQuery.of(context);
    probe.ratio = media.devicePixelRatio;
    probe.width = media.size.width;
    const style = TextStyle(fontSize: 16, color: Color(0xFF000000));
    Widget field(
      GlobalKey key,
      TextEditingController controller,
      FocusNode focus, {
      VoidCallback? submitted,
      bool pastes = false,
    }) => GestureDetector(
      key: key,
      behavior: HitTestBehavior.opaque,
      onTap: focus.requestFocus,
      child: Container(
        padding: const EdgeInsets.all(8),
        decoration: BoxDecoration(
          border: Border.all(color: const Color(0xFF204060)),
        ),
        // A field that pastes for itself reads the clipboard on the paste key, and one that copies for itself writes it on the copy
        // key, each reporting the key handled, as an app with its own composer does; the text field under it is the same as the others.
        child: Focus(
          canRequestFocus: false,
          skipTraversal: true,
          onKeyEvent: !pastes
              ? null
              : (_, event) {
                  if (event.logicalKey == LogicalKeyboardKey.enter) {
                    if (event is KeyDownEvent) probe.entered++;
                    return KeyEventResult.handled;
                  }
                  return _paste(event, controller);
                },
          child: EditableText(
            controller: controller,
            focusNode: focus,
            style: style,
            cursorColor: const Color(0xFF204060),
            backgroundCursorColor: const Color(0xFFCCCCCC),
            selectionControls: emptyTextSelectionControls,
            textInputAction: TextInputAction.done,
            // Done would take the focus away, and the checks after Enter need it kept.
            onEditingComplete: () {},
            onSubmitted: submitted == null ? null : (_) => submitted(),
          ),
        ),
      ),
    );
    Widget button(GlobalKey key, String label, VoidCallback onTap) =>
        GestureDetector(
          key: key,
          onTap: onTap,
          child: Container(
            padding: const EdgeInsets.all(8),
            color: const Color(0xFFDDDDDD),
            child: Text(label, style: style),
          ),
        );
    // A pan that records where the pointer is, so a test can tell where in the view a drag landed.
    final drag = Listener(
      onPointerDown: (event) {
        probe.dragDown = event.localPosition;
        probe.dragLast = event.localPosition;
      },
      onPointerMove: (event) => probe.dragLast = event.localPosition,
      onPointerUp: (event) {
        probe.dragLast = event.localPosition;
        probe.dragEnds++;
      },
      child: GestureDetector(
        key: probe.dragKey,
        onPanUpdate: (_) {},
        child: const SizedBox(
          height: 48,
          child: ColoredBox(color: Color(0xFFCCDDEE)),
        ),
      ),
    );
    if (filesMode) return filesPanel(context, _open);
    if (notifyMode) return notifyPanel(context, _open, _windows!);
    if (_callsMode) {
      return ColoredBox(
        color: const Color(0xFFFFFFFF),
        child: Padding(
          padding: const EdgeInsets.all(16),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text('view ${View.of(context).viewId}', style: style),
              const SizedBox(height: 12),
              Row(children: [button(probe.openKey, 'open', _open)]),
              const SizedBox(height: 12),
              Wrap(
                spacing: 8,
                runSpacing: 8,
                children: [
                  for (final name in _callNames)
                    button(
                      probe.callKeys[name]!,
                      name,
                      () => _call(context, name),
                    ),
                ],
              ),
            ],
          ),
        ),
      );
    }
    return Shortcuts(
      shortcuts: const {
        SingleActivator(LogicalKeyboardKey.keyK, control: true): _PingIntent(),
      },
      child: Actions(
        actions: {
          _PingIntent: CallbackAction<_PingIntent>(
            onInvoke: (_) {
              probe.pings++;
              return null;
            },
          ),
        },
        child: ColoredBox(
          color: const Color(0xFFFFFFFF),
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                _PasteListener(onPaste: () => probe.pastes++),
                Text('view ${View.of(context).viewId}', style: style),
                const SizedBox(height: 12),
                field(
                  probe.aKey,
                  probe.a,
                  probe.aFocus,
                  submitted: () => probe.submitted++,
                ),
                const SizedBox(height: 12),
                field(probe.bKey, probe.b, probe.bFocus),
                const SizedBox(height: 12),
                field(
                  probe.cKey,
                  probe.c,
                  probe.cFocus,
                  submitted: () => probe.enteredTwice++,
                  pastes: true,
                ),
                const SizedBox(height: 12),
                ValueListenableBuilder<int>(
                  valueListenable: shared,
                  builder: (_, value, _) => Text('shared $value', style: style),
                ),
                ValueListenableBuilder<int>(
                  valueListenable: inline,
                  builder: (_, value, _) => Text('inline $value', style: style),
                ),
                const _Spinner(),
                const SizedBox(height: 12),
                drag,
                const SizedBox(height: 12),
                Row(
                  children: [
                    button(probe.openKey, 'open', _open),
                    const SizedBox(width: 12),
                    button(probe.incKey, 'inc', () => shared.value++),
                  ],
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
