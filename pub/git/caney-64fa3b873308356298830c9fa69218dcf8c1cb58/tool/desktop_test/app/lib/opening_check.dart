// What a native window's own frame does to an app that opens one or gives it another size while a frame is drawn: `CANEY_DESKTOP_OPENING`
// names a folder, and `opening.txt` there says what came of the start `CANEY_DESKTOP_OPENING_START` names. `frame` opens a window from a
// post-frame callback of the first frame, `later` of a frame once the app is up, `build` from `initState` of the first build, `click` from
// a call outside a frame while a post-frame callback of the frame drawn meanwhile looks at the app's windows and opens one where it finds
// none; `size` and `quick` give a window, and a quick window, another size from a post-frame callback. A release build: a debug one stops
// at an assertion first. `opening.ps1` runs it.
// ignore_for_file: implementation_imports
import 'dart:async';
import 'dart:io';
import 'dart:ui' show PlatformDispatcher;

import 'package:caney/caney.dart';
import 'package:caney/src/quick_window/quick_show.dart';
import 'package:caney/src/quick_window/quick_show_io.dart';
import 'package:caney/src/quick_window/quick_window.dart'
    show quickShowForTesting;
import 'package:caney/src/windows/seam.dart' show QuickView;
import 'package:flutter/widgets.dart';

/// Runs the app and its check; [mainWindow] is the one made in Dart, null for the runner's.
void runOpeningCheck(String folder, MainWindow? mainWindow) {
  final start = Platform.environment['CANEY_DESKTOP_OPENING_START'] ?? 'frame';
  final said = File('$folder/opening.txt')..writeAsStringSync('');
  void say(String line) =>
      said.writeAsStringSync('$line\n', mode: FileMode.append, flush: true);
  final check = _Check(say);
  final binding = WidgetsFlutterBinding.ensureInitialized();
  binding.addPersistentFrameCallback((_) => check.frames++);
  FlutterError.onError = (details) =>
      check.errors.add('${details.exception}'.split('\n').first);
  PlatformDispatcher.instance.onError = (error, _) {
    check.errors.add('uncaught: ${'$error'.split('\n').first}');
    return true;
  };
  WindowsHost.run(_App(check, start), mainWindow: mainWindow);
  // Whatever becomes of the frames, the run ends and says what it saw.
  Timer(const Duration(seconds: 6), () async {
    await check.verdict(start);
    say('done');
    exit(0);
  });
}

final class _Check {
  _Check(this.say);

  final void Function(String line) say;
  final errors = <String>[];

  /// Frames drawn since the start.
  int frames = 0;

  late AppWindows windows;
  final handles = <AppWindowHandle>[];

  /// The titles of the windows whose contents were built.
  final drawn = <String>{};

  // The callbacks left in the frame that the work runs in.
  int left = 0, ran = 0;

  // Frames drawn before the call of the work returned.
  int? inside;

  void point(String what, bool held, [Object? more]) =>
      say('${held ? 'ok' : 'FAIL'}: $what${more == null ? '' : ' ($more)'}');

  AppWindowHandle? open() {
    final title = 'opening ${handles.length + 1}';
    final window = windows.open(
      WindowRequest(
        kind: title,
        title: title,
        size: const Size(400, 300),
        builder: (_) {
          drawn.add(title);
          return const ColoredBox(color: Color(0xFF604020));
        },
      ),
    );
    if (window != null) handles.add(window);
    return window;
  }

  /// [work], and how many frames were drawn inside it.
  void timed(VoidCallback work) {
    final before = frames;
    work();
    inside = frames - before;
  }

  /// [work] in a post-frame callback, with two more left in that frame.
  void inAFrame(VoidCallback work) {
    final binding = WidgetsBinding.instance;
    binding.addPostFrameCallback((_) => timed(work));
    for (var i = 0; i < 2; i++) {
      left++;
      binding.addPostFrameCallback((_) => ran++);
    }
  }

  Future<void> verdict(String start) async {
    if (inside case final count?) say('frames drawn inside the call: $count');
    if (left > 0) {
      point(
        'the callbacks left in that frame ran',
        ran == left,
        '$ran of $left',
      );
    }
    var after = true;
    WidgetsBinding.instance.scheduleForcedFrame();
    await WidgetsBinding.instance.endOfFrame.timeout(
      const Duration(seconds: 2),
      onTimeout: () => after = false,
    );
    point('a frame is drawn after it', after);
    final wanted = start == 'quick' ? 0 : 1;
    point(
      'one window is asked for, listed and drawn',
      handles.length == wanted &&
          windows.windows.length == wanted &&
          drawn.length == wanted,
      'asked ${handles.length}, listed ${windows.windows.length}, drawn ${drawn.length}',
    );
    say(
      'views: ${[for (final view in PlatformDispatcher.instance.views) '${(view.physicalSize / view.devicePixelRatio).width.round()}x${(view.physicalSize / view.devicePixelRatio).height.round()}'].join(' ')}',
    );
    point('nothing was reported', errors.isEmpty);
    final seen = <String, int>{};
    for (final error in errors) {
      seen[error] = (seen[error] ?? 0) + 1;
    }
    for (final MapEntry(:key, :value) in seen.entries) {
      say('  ${value}x $key');
    }
  }
}

final class _App extends StatefulWidget {
  const _App(this.check, this.start);

  final _Check check;
  final String start;

  @override
  State<_App> createState() => _AppState();
}

final class _AppState extends State<_App> {
  _Check get check => widget.check;

  @override
  void initState() {
    super.initState();
    check.windows = context
        .getInheritedWidgetOfExactType<AppWindowsScope>()!
        .windows;
    switch (widget.start) {
      case 'frame':
        check.inAFrame(check.open);
      case 'later':
        _later(() {
          check.inAFrame(check.open);
          WidgetsBinding.instance.scheduleFrame();
        });
      case 'build':
        check.timed(check.open);
      case 'click':
        _later(_click);
      case 'size':
        _later(_size);
      case 'quick':
        _later(_quick);
    }
  }

  // Once the app is up and at rest, outside a frame.
  void _later(VoidCallback work) => Timer(const Duration(seconds: 2), work);

  void _click() {
    var opening = false;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final listed = check.windows.windows.length;
      check.point(
        'a callback of the frame drawn meanwhile finds the window listed',
        listed == 1,
        'listed $listed, ${opening ? 'inside' : 'after'} open',
      );
      if (listed == 0) check.open();
    });
    check.timed(() {
      opening = true;
      check.open();
      opening = false;
    });
  }

  void _size() {
    final window = check.open()!;
    _later(() {
      check.inAFrame(() => window.setSize(const Size(500, 350)));
      WidgetsBinding.instance.scheduleFrame();
      _later(
        () => check.point(
          'the window has the new size',
          (window.size.width - 500).abs() < 2 &&
              (window.size.height - 350).abs() < 2,
          window.size,
        ),
      );
    });
  }

  Future<void> _quick() async {
    final show = _Unlocked();
    quickShowForTesting = show;
    check.say('the screen is locked: ${show.real.locked}');
    final quick = QuickWindow(
      windows: check.windows,
      title: 'opening quick',
      size: const Size(400, 80),
      builder: (_) => const ColoredBox(color: Color(0xFF206040)),
    );
    check.say('the quick window: ${(await quick.open()).name}');
    _later(() {
      check.inAFrame(() => quick.setSize(const Size(400, 240)));
      WidgetsBinding.instance.scheduleFrame();
    });
  }

  @override
  Widget build(BuildContext context) =>
      const ColoredBox(color: Color(0xFF204060));
}

/// The system's own way with a quick window, but for a locked screen: none opens then, and the one on the screen may be locked while this
/// runs on a desktop of its own. What is measured is what a new size does to the frame it is asked in.
final class _Unlocked implements QuickShow {
  final real = createQuickShow(() {});

  @override
  bool get locked => false;
  @override
  bool get hiddenCounts => real.hiddenCounts;
  @override
  void prepare(QuickView view) => real.prepare(view);
  @override
  Future<bool> open(QuickView view, Size size, String? token) =>
      real.open(view, size, token);
  @override
  void resize(QuickView view, Size size) => real.resize(view, size);
  @override
  Future<void> close(QuickView view, {required bool giveBack}) =>
      real.close(view, giveBack: giveBack);
}
