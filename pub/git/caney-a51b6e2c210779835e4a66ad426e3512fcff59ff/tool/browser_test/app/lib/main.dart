// The page `tool/browser_test/popup_view.mjs` drives: two text fields, a counter and two buttons in the page's own view, and the same
// panel in each window the "open" button opens, which is another view of this one app. What the person does in a view (typing,
// composing, keys, focus, close) is read back through `window.probeState()`.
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
  // Where the pointer went down and was last seen, in the drag area's own logical pixels.
  Offset? dragDown;
  Offset? dragLast;
  int dragEnds = 0;
  double ratio = 0;
  double width = 0;
  int submitted = 0;
  int pings = 0;
}

final _probes = <int, _Probe>{};
final shared = ValueNotifier<int>(0);
final inline = ValueNotifier<int>(0);
int _frames = 0;
String _refusal = '';
final _keys = <String>[];
AppWindows? _windows;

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
  'ratioQueries': WindowRatio.page?.queriesHeld,
  'available': _windows?.available,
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
          'composing': [
            entry.value.a.value.composing.start,
            entry.value.a.value.composing.end,
          ],
          'b': entry.value.b.text,
          'c': entry.value.c.text,
          'aFocus': entry.value.aFocus.hasFocus,
          'bFocus': entry.value.bFocus.hasFocus,
          'cFocus': entry.value.cFocus.hasFocus,
          'submitted': entry.value.submitted,
          'pings': entry.value.pings,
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
  _globals['probeState'] = (() => _state().toJS).toJS;
  _globals['probeReset'] = (() {
    _keys.clear();
    for (final probe in _probes.values) {
      probe.submitted = 0;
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
  WindowsHost.run(const _Panel());
}

/// Opens the panel in a window, or inline when no window opens.
String _open() {
  final windows = _windows!;
  final handle = windows.open(
    WindowRequest(
      kind: 'probe',
      title: 'caney probe window',
      size: const Size(640, 520),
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
          onKeyEvent: pastes ? (_, event) => _paste(event, controller) : null,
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
                field(probe.cKey, probe.c, probe.cFocus, pastes: true),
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
