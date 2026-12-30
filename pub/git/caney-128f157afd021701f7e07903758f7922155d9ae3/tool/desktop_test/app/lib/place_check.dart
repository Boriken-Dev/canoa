// Windows opened in a place and moved: `CANEY_DESKTOP_PLACE` names a folder, and `place.txt` there says what was asked, where each
// window then was as the system tells it, and how many frames were drawn inside a call. With `CANEY_DESKTOP_PLACE_STEP` it
// checks the windows of last time instead, one start at a time: `quit`, `kill`, `window` (Windows and macOS) and `wait` leave
// windows open and end so, or wait to be ended, and `again` opens them again. The app checks itself; `place.ps1` (Windows, on a desktop never
// shown), `check_linux.sh --only place` and `check_macos.sh --only place` run it. `CANEY_DESKTOP_PLACE_STATES=none` leaves out
// what needs a window manager that maximises, minimises and fills the screen.
// ignore_for_file: implementation_imports, invalid_use_of_visible_for_testing_member
import 'dart:async';
import 'dart:ffi' hide Size;
import 'dart:io';
import 'dart:ui' show Display, PlatformDispatcher;

import 'package:caney/caney.dart';
import 'package:caney/src/files/linux_gtk.dart' show gtkViewOf;
import 'package:caney/src/files/win32_files.dart' show topLevelWindowOf;
import 'package:caney/src/windows/place_fit.dart' show WorkArea;
import 'package:caney/src/windows/place_system.dart';
import 'package:caney/src/windows/place_system_io.dart' show createPlaceSystem;
import 'package:caney/src/windows/seam.dart' show changeAsPerson, isMaximizedOf;
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

/// Runs the app and its check; [mainWindow] is the one made in Dart, null for the runner's.
void runPlaceCheck(String folder, MainWindow? mainWindow) {
  final step = switch (Platform.environment['CANEY_DESKTOP_PLACE_STEP']) {
    '' => null,
    final it => it,
  };
  final said = File('$folder/place.txt')..writeAsStringSync('');
  void say(String line) =>
      said.writeAsStringSync('$line\n', mode: FileMode.append, flush: true);
  final check = _Check(say);
  final places = step == null
      ? null
      : WindowPlaces(
          fileLayoutStore('$folder/last.json'),
          rememberOpen: true,
          onError: (error, _) => say('FAIL: the store: $error'),
        );
  final binding = WidgetsFlutterBinding.ensureInitialized();
  binding.addPersistentFrameCallback((_) => check.frames++);
  FlutterError.onError = (details) =>
      check.say('FAIL: reported: ${'${details.exception}'.split('\n').first}');
  PlatformDispatcher.instance.onError = (error, _) {
    check.say('FAIL: uncaught: ${'$error'.split('\n').first}');
    return true;
  };
  WindowsHost.run(_App(check), mainWindow: mainWindow, places: places);
  Timer(const Duration(seconds: 2), () async {
    var end = 'exit';
    try {
      if (places == null) {
        await check.run();
      } else {
        check.store = File('$folder/last.json');
        end = await check.last(places, step!);
      }
    } catch (error, stack) {
      say('FAIL: $error\n$stack');
    }
    say('done');
    switch (end) {
      case 'quit':
        await quitApp();
      case 'window':
        _closeWindow(check.mainView);
      case 'wait':
        break;
      case 'kill':
        // Nothing of the app runs after it: what was written as the windows opened is all the next start has.
        Process.killPid(pid, ProcessSignal.sigkill);
      default:
        exit(0);
    }
  });
}

// As a person closes the window of [view], from inside: a script reaches no desktop that is never shown, and on macOS would
// need a permission.
void _closeWindow(int view) {
  if (Platform.isMacOS) {
    unawaited(
      const MethodChannel('caney_check/drive')
          .invokeMethod<void>('close', {'view': view}),
    );
    return;
  }
  final post = DynamicLibrary.open('user32.dll')
      .lookupFunction<
        Int32 Function(Pointer<Void>, Uint32, IntPtr, IntPtr),
        int Function(Pointer<Void>, int, int, int)
      >('PostMessageW');
  // WM_CLOSE.
  post(Pointer.fromAddress(topLevelWindowOf(view)), 0x10, 0, 0);
}

// Where the window of [view] ends below with what the window manager draws around it, asked of GDK itself.
int _gdkBottom(int view) {
  final process = DynamicLibrary.process();
  final toplevel = process
      .lookupFunction<
        Pointer<Void> Function(Pointer<Void>),
        Pointer<Void> Function(Pointer<Void>)
      >('gtk_widget_get_toplevel');
  final gdkWindow = process
      .lookupFunction<
        Pointer<Void> Function(Pointer<Void>),
        Pointer<Void> Function(Pointer<Void>)
      >('gtk_widget_get_window');
  final extents = process
      .lookupFunction<
        Void Function(Pointer<Void>, Pointer<Void>),
        void Function(Pointer<Void>, Pointer<Void>)
      >('gdk_window_get_frame_extents');
  final allocate = process
      .lookupFunction<
        Pointer<Void> Function(IntPtr),
        Pointer<Void> Function(int)
      >('g_malloc0');
  final free = process
      .lookupFunction<
        Void Function(Pointer<Void>),
        void Function(Pointer<Void>)
      >('g_free');
  final memory = allocate(16);
  try {
    extents(gdkWindow(toplevel(Pointer.fromAddress(gtkViewOf(view)))), memory);
    final numbers = memory.cast<Int32>();
    return numbers[1] + numbers[3];
  } finally {
    free(memory);
  }
}

String _rect(Rect rect) =>
    '${rect.left.round()},${rect.top.round()} ${rect.width.round()}x${rect.height.round()}';

Future<void> _rest([int milliseconds = 1200]) =>
    Future<void>.delayed(Duration(milliseconds: milliseconds));

// macOS animates a window as it opens, closes, zooms, is minimised and fills the screen: seconds, on a machine that draws
// with the processor.
Future<void> _settled() => _rest(Platform.isMacOS ? 12000 : 1200);

final class _Check {
  _Check(this.say);

  final void Function(String line) say;
  final PlaceSystem? system = createPlaceSystem();
  late AppWindows windows;

  final states = Platform.environment['CANEY_DESKTOP_PLACE_STATES'] != 'none';

  /// Frames drawn since the start.
  int frames = 0;

  late int mainView;

  /// The store of the windows of last time.
  File? store;

  final contexts = <String, BuildContext>{};

  // How each window was as its contents were first built.
  final first = <String, ({bool shown, WorkArea? frame})>{};

  void point(String what, bool held, [Object? more]) =>
      say('${held ? 'ok' : 'FAIL'}: $what${more == null ? '' : ' ($more)'}');

  int view(String title) => View.of(contexts[title]!).viewId;

  Rect frame(String title) => system!.frameOf(view(title))!.area;

  WindowRequest request(
    String title, {
    WindowPlace? place,
    Map<String, String> args = const {},
  }) => WindowRequest(
    kind: title,
    title: title,
    args: args,
    size: const Size(400, 300),
    place: place,
    builder: (_) => _Window(this, title),
  );

  AppWindowHandle open(
    String title, {
    WindowPlace? place,
    Map<String, String> args = const {},
  }) => windows.open(request(title, place: place, args: args))!;

  // What a start of last time sees at [when]: each open window as the system tells it, and what the store holds.
  void saw(String when) {
    for (final window in windows.windows) {
      final title = window.request.kind;
      if (window.isClosed || !contexts.containsKey(title)) continue;
      final system = this.system;
      final frame = system?.frameOf(view(title))?.area;
      say(
        '  $when: $title ${frame == null ? 'tells no place' : 'at ${_rect(frame)}'}, '
        '${system == null || system.shown(view(title)) ? 'shown' : 'not shown'}, '
        '${isMaximizedOf(contexts[title]!) ? 'maximised' : 'plain'}',
      );
    }
    final kept = store!;
    say(
      '  $when: the store: ${kept.existsSync() ? kept.readAsStringSync() : 'none'}',
    );
  }

  // Leaves windows open for the next start, or opens those of the last one; answers how this start ends.
  Future<String> last(WindowPlaces places, String step) async {
    final system = this.system;
    say('step $step');
    for (final last in places.lastOpen) {
      say(
        '  of last time: ${last.kind} "${last.title}" ${last.args} ${last.placement.name}',
      );
    }
    say(
      '  as it starts: the store: ${store!.existsSync() ? store!.readAsStringSync() : 'none'}',
    );
    if (system != null) {
      say('  work area ${_rect(system.areas.first.area)}');
    }
    if (step != 'again') {
      open(
        'run',
        place: system == null ? null : const WindowPlace(Offset(40, 30)),
        args: {'id': '1'},
      );
      open('log');
      final gone = open('gone');
      await _settled();
      saw('opened');
      if (states) changeAsPerson(contexts['log']!, maximized: true);
      await _settled();
      saw('log maximised');
      gone.close();
      await _settled();
      saw('as it ends');
      point('left two windows open', windows.windows.length == 2);
      return step;
    }
    final told = places.lastOpen;
    point(
      'told of the two left open, not of the closed one',
      told.map((it) => it.kind).join(' ') == 'run log' &&
          told.first.args['id'] == '1',
    );
    final refused = places.openAgain(
      windows,
      (it) => request(it.kind, args: it.args),
    );
    point('none refused', refused.isEmpty);
    await _settled();
    saw('opened again');
    point('both are open', windows.windows.length == 2);
    point('nothing is left to offer', places.lastOpen.isEmpty);
    if (system != null) {
      at('the placed one is where it was', 'run', const Offset(40, 30));
    }
    if (states) {
      point('the maximised one is maximised', isMaximizedOf(contexts['log']!));
      point('the other is not', !isMaximizedOf(contexts['run']!));
    }
    for (final window in windows.windows) {
      window.close();
    }
    await _settled();
    saw('both closed');
    return 'exit';
  }

  // Where the top left corner is to be for [at], on the main display.
  Offset corner(Offset at) {
    final area = system!.areas.first;
    return area.area.topLeft + at * area.scale;
  }

  void at(String what, String title, Offset at, [Size? size]) {
    final is_ = frame(title);
    final wanted = corner(at);
    point(
      what,
      (is_.topLeft - wanted).distance <= 2 &&
          (size == null ||
              ((is_.width - size.width).abs() <= 2 &&
                  (is_.height - size.height).abs() <= 2)),
      'at ${_rect(is_)}, asked ${wanted.dx.round()},${wanted.dy.round()}',
    );
  }

  Future<void> run() async {
    final system = this.system;
    say('places: ${system?.runtimeType ?? 'not told'}');
    for (final Display display in PlatformDispatcher.instance.displays) {
      say(
        'display ${display.id}: ${display.size.width.round()}x${display.size.height.round()} at ${display.devicePixelRatio}',
      );
    }
    if (system == null) return _none();
    for (final area in system.areas) {
      say('work area ${_rect(area.area)} at ${area.scale}');
    }
    for (final display in PlatformDispatcher.instance.displays) {
      final area = system.areaOf(display);
      point(
        'display ${display.id} is found',
        area != null,
        area == null ? null : _rect(area.area),
      );
    }

    final a = open('place a', place: const WindowPlace(Offset(40, 30)));
    await _rest();
    at('opens at the place asked for', 'place a', const Offset(40, 30));
    if (first['place a'] case (:final shown, :final frame?)) {
      say(
        'at its first build: ${shown ? 'on the screen' : 'not yet shown'}, at ${_rect(frame.area)}',
      );
    }

    var size = frame('place a').size;
    var before = frames;
    var answer = a.setPlace(const WindowPlace(Offset(200, 100)));
    say('frames drawn inside setPlace, outside a frame: ${frames - before}');
    point('setPlace answers that there is a way', answer);
    await _rest();
    at(
      'setPlace moves it, in its size',
      'place a',
      const Offset(200, 100),
      size,
    );

    Offset? atReturn;
    final done = Completer<void>();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      answer = a.setPlace(const WindowPlace(Offset(60, 60)));
      atReturn = frame('place a').topLeft;
      done.complete();
    });
    WidgetsBinding.instance.scheduleFrame();
    await done.future;
    say(
      'in a frame: answered $answer, at ${atReturn!.dx.round()},${atReturn!.dy.round()} as it answered',
    );
    await _rest();
    at(
      'setPlace asked in a frame is done after it',
      'place a',
      const Offset(60, 60),
      size,
    );

    // The system's own call, to see which of the two draws a frame inside it.
    final now = frame('place a');
    before = frames;
    system.place(view('place a'), now.shift(const Offset(30, 20)));
    say('frames drawn inside a move alone: ${frames - before}');
    await _rest();
    before = frames;
    system.place(
      view('place a'),
      (now.topLeft + const Offset(60, 40)) &
          Size(now.width + 40, now.height + 30),
    );
    say('frames drawn inside a move with another size: ${frames - before}');
    await _rest();

    if (states) await _states(a);

    size = frame('place a').size;
    a.setPlace(const WindowPlace(Offset(100000, 100000)));
    await _rest();
    final area = system.areas.first.area;
    final there = frame('place a');
    point(
      'a place out of reach is brought into the work area',
      (there.right - area.right).abs() <= 2 &&
          (there.bottom - area.bottom).abs() <= 2 &&
          (there.width - size.width).abs() <= 2,
      'at ${_rect(there)} in ${_rect(area)}',
    );
    // Said and not judged: AppKit may take such a window for a zoomed one, which `setPlace` would restore first.
    if (Platform.isMacOS) {
      system.place(view('place a'), area);
      await _settled();
      say(
        'one that fills the work area is ${isMaximizedOf(contexts['place a']!) ? 'taken for maximised' : 'plain'}',
      );
    }
    if (Platform.isLinux) {
      final bottom = _gdkBottom(view('place a'));
      point(
        'with its title bar in the work area too',
        bottom <= area.bottom + 2,
        'it ends at $bottom, the work area at ${area.bottom.round()}',
      );
    }

    final opened = Completer<void>();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      open('place b', place: const WindowPlace(Offset(80, 80)));
      opened.complete();
    });
    WidgetsBinding.instance.scheduleFrame();
    await opened.future;
    await _rest();
    at(
      'one asked for in a frame opens at its place',
      'place b',
      const Offset(80, 80),
    );

    final c = open('place c');
    await _rest();
    say('one with no place asked opens at ${_rect(frame('place c'))}');
    c.close();
    point(
      'a closed one answers false',
      !c.setPlace(const WindowPlace(Offset.zero)),
    );
    a.close();
  }

  // Maximised, minimised and over the whole screen: what a place asked for does then.
  Future<void> _states(AppWindowHandle a) async {
    changeAsPerson(contexts['place a']!, maximized: true);
    await _settled();
    point('it is maximised', isMaximizedOf(contexts['place a']!));
    a.setPlace(const WindowPlace(Offset(50, 50)));
    await _settled();
    point('a maximised one is restored', !isMaximizedOf(contexts['place a']!));
    at('and moved', 'place a', const Offset(50, 50));

    changeAsPerson(contexts['place a']!, minimized: true);
    await _settled();
    point(
      'a minimised one answers false',
      !a.setPlace(const WindowPlace(Offset(10, 10))),
    );
    changeAsPerson(contexts['place a']!, minimized: false);
    await _settled();

    changeAsPerson(contexts['place a']!, fullscreen: true);
    await _settled();
    point(
      'one in full screen answers false',
      !a.setPlace(const WindowPlace(Offset(10, 10))),
    );
    changeAsPerson(contexts['place a']!, fullscreen: false);
    await _settled();
  }

  // Wayland: the window opens, and there is no way to say where.
  Future<void> _none() async {
    final window = open('place a', place: const WindowPlace(Offset(40, 30)));
    await _rest();
    point('it opens all the same', contexts.containsKey('place a'));
    point(
      'setPlace answers that there is no way',
      !window.setPlace(const WindowPlace(Offset(40, 30))),
    );
    window.close();
  }
}

final class _App extends StatelessWidget {
  const _App(this.check);

  final _Check check;

  @override
  Widget build(BuildContext context) {
    check.windows = AppWindows.of(context);
    check.mainView = View.of(context).viewId;
    return const ColoredBox(color: Color(0xFF204060));
  }
}

final class _Window extends StatelessWidget {
  const _Window(this.check, this.title);

  final _Check check;
  final String title;

  @override
  Widget build(BuildContext context) {
    check.contexts[title] = context;
    final view = View.of(context).viewId;
    final system = check.system;
    check.first[title] ??= (
      shown: system?.shown(view) ?? false,
      frame: system?.frameOf(view),
    );
    return const ColoredBox(color: Color(0xFF604020));
  }
}
