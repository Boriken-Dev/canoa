// Keys that work in every program and the quick window: `CANEY_DESKTOP_ANYWHERE` names a folder, and `anywhere.txt` there says, a line each, what the
// app heard. The key opens and closes the quick window; `CANEY_DESKTOP_ANYWHERE_KEY` is its chord, else Ctrl+Alt+Shift+F24, which no keyboard here
// has. On Windows the app checks itself, with the press put into the queue of the keys' thread, and ends: with a main window made in Dart, with
// the runner's own (CANEY_DESKTOP_MAIN=runner), and at once with the keys still its own (CANEY_DESKTOP_ANYWHERE_HOW=atonce). With `person` there
// it is for a person at the screen, with the lines written into `orders.txt` in the folder. Set `CANEY_DESKTOP_ANYWHERE_CONTENT=material`
// in that mode to open a MaterialApp with a TextField. On Linux it does what the lines on its
// standard input say: `open`, `close`, `size WIDTH HEIGHT`, `where`, `hide` and `quit` (`tray_linux.py`). On macOS a person writes them, `later`, which opens
// it after 3 seconds, and `login`, `login on` and `login off`, which are of the person's real sign-in.
// ignore_for_file: implementation_imports
import 'dart:async';
import 'dart:convert';
import 'dart:ffi' hide Size;
import 'dart:io';
import 'dart:ui' show AppExitType, FlutterView;

import 'package:caney/caney.dart';
import 'package:caney/src/anywhere_keys/anywhere_keys.dart'
    show anywhereSystemForTesting;
import 'package:caney/src/anywhere_keys/anywhere_system.dart';
import 'package:caney/src/anywhere_keys/win32_anywhere_keys.dart';
import 'package:caney/src/files/win32_files.dart' show topLevelWindowOf;
import 'package:caney/src/login_start/win32_login_start.dart';
import 'package:caney/src/quick_window/quick_show.dart';
import 'package:caney/src/quick_window/quick_window.dart'
    show quickShowForTesting;
import 'package:caney/src/quick_window/win32_quick_show.dart';
import 'package:caney/src/windows/app_life.dart';
import 'package:caney/src/windows/seam.dart' show QuickView;
import 'package:caney/src/windows/win32_places.dart';
import 'package:caney/src/windows/win32_procedure.dart';
import 'package:caney/src/windows/x11_places.dart';
import 'package:caney/testing.dart' show TestPersonHere;
import 'package:flutter/widgets.dart';
import 'package:material_ui/material_ui.dart' as material;

const anywhereTitle = 'caney anywhere main',
    quickTitle = 'caney anywhere quick';

late FlutterView _view, _second;
int _built = 0;

// What the main window's guard was asked, and what it answers.
int _asked = 0;
bool _mayClose = true;

/// What the person types; it says each text.
final class _Line extends StatefulWidget {
  const _Line(this.say, {this.materialField = false, this.afterFirstFrame});

  final void Function(String line) say;
  final bool materialField;
  final VoidCallback? afterFirstFrame;

  @override
  State<_Line> createState() => _LineState();
}

final class _LineState extends State<_Line> {
  final _text = TextEditingController();
  final _focus = FocusNode();

  @override
  void initState() {
    super.initState();
    _built++;
    _text.addListener(() => widget.say('typed ${_text.text}'));
    if (widget.materialField) {
      _focus.addListener(() => widget.say('field focused ${_focus.hasFocus}'));
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) widget.afterFirstFrame?.call();
      });
    }
  }

  @override
  void dispose() {
    _text.dispose();
    _focus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    _view = View.of(context);
    if (widget.materialField) {
      return material.TextField(
        controller: _text,
        focusNode: _focus,
        autofocus: true,
      );
    }
    return ColoredBox(
      color: const Color(0xFF0000FF),
      child: EditableText(
        controller: _text,
        focusNode: _focus,
        autofocus: true,
        style: const TextStyle(color: Color(0xFFFFFFFF), fontSize: 20),
        cursorColor: const Color(0xFFFFFFFF),
        backgroundCursorColor: const Color(0xFFFFFFFF),
      ),
    );
  }
}

/// The lines of [orders] as they are written.
Stream<String> _linesOf(File orders) async* {
  for (var done = 0; ;) {
    await Future<void>.delayed(const Duration(milliseconds: 300));
    if (!orders.existsSync()) continue;
    final lines = orders.readAsLinesSync();
    yield* Stream.fromIterable(lines.skip(done));
    done = lines.length;
  }
}

Future<void> runAnywhereCheck(String folder, List<String> arguments) async {
  void say(String line) =>
      File('$folder/anywhere.txt')
          .writeAsStringSync('$line\n', mode: FileMode.append, flush: true);
  final how = Platform.environment['CANEY_DESKTOP_ANYWHERE_HOW'];
  final person = Platform.isMacOS || how == 'person';
  // Before the app ends its first look at the system.
  final windows32 = Platform.isWindows && !person ? Win32AnywhereKeys() : null;
  if (windows32 != null) {
    anywhereSystemForTesting = windows32;
    // Nothing of it is on the screen, so it runs also while the person at the computer has it locked.
    quickShowForTesting = _Unlocked();
  }
  final runner = Platform.environment['CANEY_DESKTOP_MAIN'] == 'runner';
  final built = Completer<AppWindows>();
  WindowsHost.run(
    Directionality(
      textDirection: TextDirection.ltr,
      child: CloseGuard(
        holds: () => true,
        ask: (_) async {
          _asked++;
          if (person && runner) say('asked $_asked');
          return person && runner ? _asked > 1 : _mayClose;
        },
        child: Builder(
          builder: (context) {
            if (!built.isCompleted) built.complete(AppWindows.of(context));
            return const ColoredBox(color: Color(0xFF205030));
          },
        ),
      ),
    ),
    mainWindow: runner
        ? null
        : const MainWindow(
            size: Size(500, 400),
            title: anywhereTitle,
            closing: MainClosing.hides,
          ),
  );
  final windows = await built.future;
  if (windows32 != null) TestPersonHere();
  appLife.reachable.value = true;
  final materialContent =
      person &&
      Platform.environment['CANEY_DESKTOP_ANYWHERE_CONTENT'] == 'material';
  const materialSize = Size(620, 120);
  late final QuickWindow quick;
  quick = QuickWindow(
    windows: windows,
    title: quickTitle,
    size: materialContent ? materialSize : const Size(640, 60),
    builder: (_) => materialContent
        ? material.MaterialApp(
            home: material.Scaffold(
              body: _Line(
                say,
                materialField: true,
                afterFirstFrame: () => quick.setSize(const Size(620, 160)),
              ),
            ),
          )
        : Directionality(
            textDirection: TextDirection.ltr,
            child: MediaQuery(data: const MediaQueryData(), child: _Line(say)),
          ),
  );
  quick.isOpen.addListener(() {
    if (materialContent && !quick.isOpen.value) quick.setSize(materialSize);
    say('quick ${quick.isOpen.value}');
  });
  AnywhereKeys.states.addListener(
    () => say('key ${AnywhereKeys.states.value['quick']?.state.name}'),
  );
  void pressed() {
    say('pressed');
    unawaited(quick.toggle());
  }

  await AnywhereKeys.follow(
    ShortcutTable([
      ShortcutSpec.anywhere(
        id: 'quick',
        what: 'Open the quick window',
        keys:
            Platform.environment['CANEY_DESKTOP_ANYWHERE_KEY'] ??
            'Ctrl+Alt+Shift+F24',
      ),
    ]),
    {'quick': pressed},
  );
  if (windows32 != null) {
    // A press would come to nobody: a session with no desktop has no keys, and another program may have these.
    final state = AnywhereKeys.states.value['quick']?.state;
    if (state != AnywhereKeyState.on) {
      say('FAIL: Windows gives the keys ($state)');
      say('the end: nothing else is tried without them');
      exit(1);
    }
    say('ok: Windows gives the keys');
    if (how == 'atonce') return _endAtOnce(say);
    final press =
        Platform.environment['CANEY_DESKTOP_ANYWHERE_NO_HOTKEY_MESSAGE'] == '1'
        ? pressed
        : () => _pressIn(windows32);
    return runner
        ? _checkRunner(say, quick, press)
        : _checkWindows(say, windows, quick, windows32, press);
  }
  final login = LoginStart(app: 'dev.caney.desktop_test', name: 'caney test');
  if (person) say('begun at sign-in: ${await login.begun(arguments)}');
  say('ready');
  await for (final line
      in Platform.isWindows
          ? _linesOf(File('$folder/orders.txt'))
          : stdin.transform(utf8.decoder).transform(const LineSplitter())) {
    switch (line.split(' ')) {
      case ['open']:
        say('opened ${(await quick.open()).name}');
      case ['later']:
        await Future<void>.delayed(const Duration(seconds: 3));
        say('opened ${(await quick.open()).name}');
      case ['login']:
        say('login ${(await login.state()).name}');
      case ['login', final word]:
        say('login ${(await login.set(word == 'on')).name}');
      case ['close']:
        await quick.close();
        say('closed');
      case ['size', final width, final height]:
        quick.setSize(Size(double.parse(width), double.parse(height)));
      case ['where']:
        final places = X11Places(), at = places.frameOf(_view.viewId)?.area;
        final all = places.areas.first.area;
        say(
          'at ${at?.left.round()} ${at?.top.round()} ${at?.width.round()} ${at?.height.round()} of ${all.width.round()} ${all.height.round()}',
        );
      case ['hide']:
        windows.main!.hide();
      case ['quit']:
        unawaited(quitApp());
    }
  }
}

final _user32 = DynamicLibrary.open('user32.dll');
final _getLong = _user32
    .lookupFunction<IntPtr Function(IntPtr, Int32), int Function(int, int)>(
      'GetWindowLongPtrW',
    );
final _visible = _user32
    .lookupFunction<Int32 Function(IntPtr), int Function(int)>(
      'IsWindowVisible',
    );
final _post = _user32
    .lookupFunction<
      Int32 Function(Uint32, Uint32, UintPtr, IntPtr),
      int Function(int, int, int, int)
    >('PostThreadMessageW');
final _cursor = _user32
    .lookupFunction<
      Int32 Function(Pointer<Int32>),
      int Function(Pointer<Int32>)
    >('GetCursorPos');
final _allocate = DynamicLibrary.open('ole32.dll')
    .lookupFunction<
      Pointer<Int32> Function(IntPtr),
      Pointer<Int32> Function(int)
    >('CoTaskMemAlloc');

final _activeWindow = _user32.lookupFunction<IntPtr Function(), int Function()>(
  'GetActiveWindow',
);
final _setActive = _user32
    .lookupFunction<IntPtr Function(IntPtr), int Function(int)>(
      'SetActiveWindow',
    );
final _foreground = _user32.lookupFunction<IntPtr Function(), int Function()>(
  'GetForegroundWindow',
);
final _isWindow = _user32
    .lookupFunction<Int32 Function(IntPtr), int Function(int)>('IsWindow');
final _postTo = _user32
    .lookupFunction<
      Int32 Function(IntPtr, Uint32, UintPtr, IntPtr),
      int Function(int, int, int, int)
    >('PostMessageW');

Future<void> _wait([int ms = 600]) =>
    Future<void>.delayed(Duration(milliseconds: ms));

void Function(String point, bool held, [Object? more]) _checks(
  void Function(String line) say,
) =>
    (point, held, [more]) =>
        say('${held ? 'ok' : 'FAIL'}: $point${held ? '' : ' ($more)'}');

// WM_HOTKEY of the first keys asked for.
void _pressIn(Win32AnywhereKeys keys) => _post(keys.thread!, 0x312, 1, 0);

final _enumerate = _user32
    .lookupFunction<
      Int32 Function(
        Pointer<NativeFunction<Int32 Function(IntPtr, IntPtr)>>,
        IntPtr,
      ),
      int Function(Pointer<NativeFunction<Int32 Function(IntPtr, IntPtr)>>, int)
    >('EnumWindows');
final _processOf = _user32
    .lookupFunction<
      Uint32 Function(IntPtr, Pointer<Int32>),
      int Function(int, Pointer<Int32>)
    >('GetWindowThreadProcessId');
final _classOf = _user32
    .lookupFunction<
      Int32 Function(IntPtr, Pointer<Uint16>, Int32),
      int Function(int, Pointer<Uint16>, int)
    >('GetClassNameW');

/// The kinds of the app's windows on this desktop.
List<String> _windowsOfApp() {
  final memory = _allocate(512), found = <String>[];
  final hears = NativeCallable<Int32 Function(IntPtr, IntPtr)>.isolateLocal((
    int window,
    int _,
  ) {
    _processOf(window, memory);
    if (memory.value == pid) {
      final length = _classOf(window, memory.cast(), 256);
      found.add(
        String.fromCharCodes(memory.cast<Uint16>().asTypedList(length)),
      );
    }
    return 1;
  }, exceptionalReturn: 0);
  _enumerate(hears.nativeFunction, 0);
  hears.close();
  return found..sort();
}

/// Beside the runner's own window, which Flutter's engine asks only as the last one, hidden ones counted.
Future<void> _checkRunner(
  void Function(String line) say,
  QuickWindow quick,
  VoidCallback press,
) async {
  final check = _checks(say);
  await _wait(2000);
  final main = topLevelWindowOf(
    WidgetsBinding.instance.platformDispatcher.implicitView!.viewId,
  );
  final before = _windowsOfApp();
  for (var i = 1; i <= 2; i++) {
    press();
    await _wait(1500);
    check('the press opens the quick window, $i', quick.isOpen.value);
    final window = topLevelWindowOf(_view.viewId);
    check('it is on its desktop, $i', _visible(window) != 0);
    await quick.close();
    await _wait();
    check('closed it is gone, $i', _isWindow(window) == 0);
  }
  final after = _windowsOfApp();
  check(
    'the app has the windows it had before the first',
    '$after' == '$before',
    '$before, then $after',
  );
  if (after.length == 1) {
    _mayClose = false;
    // WM_CLOSE, as the title bar's button gives it.
    _postTo(main, 0x10, 0, 0);
    await _wait(1000);
    check(
      'the runner\'s window asks its guard after that, and stays',
      _asked == 1 && _isWindow(main) != 0,
      'asked $_asked',
    );
    _mayClose = true;
  } else {
    // Flutter's engine counts them too, so that it asks nobody here, with a quick window or without one.
    say(
      'not judged, that the runner\'s window asks its guard: Windows has windows of its own in the app: ${after.join(', ')}',
    );
  }
  say('the end: the main window closes now, and the app has its keys still');
  _postTo(main, 0x10, 0, 0);
}

/// The engine goes with nothing done before: Dart waits for the thread of the keys then.
Future<void> _endAtOnce(void Function(String line) say) async {
  await _wait(1000);
  say('the end: the app ends at once');
  await WidgetsBinding.instance.exitApplication(AppExitType.required);
}

Future<void> _checkWindows(
  void Function(String line) say,
  AppWindows windows,
  QuickWindow quick,
  Win32AnywhereKeys keys,
  VoidCallback press,
) async {
  final check = _checks(say);
  const wait = _wait;

  final other = Win32AnywhereKeys();
  final wish = (
    id: 'other',
    what: 'Other',
    keys: ShortcutTable.parse('Ctrl+Alt+Shift+F24')!,
  );
  final others = await other.set([wish], _Nobody());
  check(
    'and to nobody else meanwhile',
    others['other']!.state == AnywhereKeyState.taken,
    others,
  );
  await other.stop();

  final numbers = _allocate(8);
  final places = Win32Places();
  Rect at(Size size) {
    _cursor(numbers);
    return quickFrame(
      Offset(numbers[0].toDouble(), numbers[1].toDouble()),
      size,
      places.areas,
    );
  }

  bool near(Rect? one, Rect other) =>
      one != null &&
      (one.topLeft - other.topLeft).distance < 2 &&
      (one.bottomRight - other.bottomRight).distance < 2;

  var window = 0;
  for (var i = 1; i <= 3; i++) {
    press();
    await wait(i == 1 ? 2500 : 900);
    check('the press opens the quick window, $i', quick.isOpen.value);
    if (!quick.isOpen.value) exit(1);
    final view = _view.viewId;
    window = topLevelWindowOf(view);
    check('it is on its desktop, $i', _visible(window) != 0);
    check('its contents were built anew, $i', _built == i, _built);
    final style = _getLong(window, -16), more = _getLong(window, -20);
    check(
      'with no title and no border, over the others, in no list of windows, $i',
      // WS_POPUP, WS_CAPTION and WS_THICKFRAME; WS_EX_TOPMOST, WS_EX_TOOLWINDOW and WS_EX_APPWINDOW.
      style & 0x80000000 != 0 &&
          style & 0x00C40000 == 0 &&
          more & 0x88 == 0x88 &&
          more & 0x40000 == 0,
      '${style.toRadixString(16)} ${more.toRadixString(16)}',
    );
    const small = Size(640, 60), large = Size(640, 400);
    final frame = places.frameOf(view);
    check(
      'where the pointer\'s display has it, $i',
      near(frame?.area, at(small)),
      frame,
    );
    final size = _view.physicalSize / _view.devicePixelRatio;
    check(
      'Flutter draws in all of it, $i',
      (size.width - small.width).abs() < 2 &&
          (size.height - small.height).abs() < 2,
      size,
    );
    quick.setSize(large);
    await wait(300);
    final grown = places.frameOf(view);
    check('it grows downwards, $i', near(grown?.area, at(large)), grown);
    quick.setSize(small);
    await wait(200);
    if (i.isOdd) {
      await quick.close();
    } else {
      // It has no keyboard on this desktop, so the key raises it and does not close it.
      press();
      await wait(1500);
      check(
        'a press where it lacks the keyboard keeps it, $i',
        quick.isOpen.value,
      );
      await quick.close();
    }
    check(
      'closed it is off the desktop, $i',
      _visible(window) == 0 && !quick.isOpen.value,
    );
  }
  // Another window of the app takes over from it. Flutter asks for the window in front, and this desktop has none: that the quick window goes is
  // not seen here, only that Windows still names it the active one as it tells it, and no more after the message.
  final second = windows.open(
    WindowRequest(
      kind: 'second',
      title: 'caney anywhere second',
      size: const Size(400, 300),
      builder: (context) {
        _second = View.of(context);
        return const ColoredBox(color: Color(0xFF502030));
      },
    ),
  )!;
  await wait(1500);
  press();
  await wait(1500);
  window = topLevelWindowOf(_view.viewId);
  _setActive(window);
  final during = <bool>[], after = <bool>[];
  final hears = ProcedureBefore(Pointer.fromAddress(window), (
    message,
    wParam,
    _,
  ) {
    // WM_ACTIVATE of a window that is active no longer.
    if (message == 6 && wParam & 0xFFFF == 0) {
      during.add(_activeWindow() == window);
      Timer.run(() => after.add(_activeWindow() == window));
    }
    return null;
  });
  _setActive(topLevelWindowOf(_second.viewId));
  await wait();
  hears.end();
  check(
    'the window that is left is told so while it is still the active one, and is not after the message',
    '$during $after' == '[true] [false]',
    '$during $after',
  );
  say(
    'in front on this desktop: ${_foreground() == 0 ? 'nothing' : 'a window'}',
  );
  await quick.close();
  second.close();
  await quick.dispose();
  await wait(300);

  final own = 'Software\\caney_test_$pid';
  final login = Win32LoginStart(
    app: 'caney',
    program: Platform.resolvedExecutable,
    word: '--background',
    run: '$own\\Run',
    approved: '$own\\Approved',
  );
  final states = [await login.state()];
  await login.set(on: true);
  states.add(await login.state());
  await login.set(on: false);
  states.add(await login.state());
  await Process.run('reg', ['delete', 'HKCU\\$own', '/f']);
  check(
    'an entry for the sign-in is written and taken away, in a key of this check',
    '${states.map((state) => state.name)}' == '(off, on, off)',
    states,
  );
  await AnywhereKeys.clear();
  check('the keys are let go', keys.thread == null);
  say('the end: the app quits now');
  await quitApp();
}

/// What Windows does where the session is not locked.
final class _Unlocked implements QuickShow {
  final _show = Win32QuickShow();
  @override
  bool get hiddenCounts => _show.hiddenCounts;
  @override
  bool get locked => false;
  @override
  void prepare(QuickView view) => _show.prepare(view);
  @override
  Future<bool> open(QuickView view, Size size, String? token) =>
      _show.open(view, size, token);
  @override
  void resize(QuickView view, Size size) => _show.resize(view, size);
  @override
  Future<void> close(QuickView view, {required bool giveBack}) =>
      _show.close(view, giveBack: giveBack);
}

final class _Nobody implements AnywhereHost {
  @override
  void pressed(String id, {String? token}) {}
  @override
  void changed(String id, AnywhereKey key) {}
}
