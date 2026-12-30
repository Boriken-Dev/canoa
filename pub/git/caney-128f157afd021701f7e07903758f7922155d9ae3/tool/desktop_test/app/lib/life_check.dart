// An app that lives on with no window, on Windows and Linux (and macOS, `minimize` and `keys` alone): `CANEY_DESKTOP_LIFE` names a folder, and
// `life.txt` there says each point that held. The app is told that the person can get it back without its window, or cannot. It ends by `quitApp`. `CANEY_DESKTOP_LIFE_START` says how
// it starts: `window`, `none` (with no window), `early` (its window hidden before the first frame), `refused` (with its window; the app asks for
// its end, which is refused, and quits after that), or, on Windows, both out of reach, `kept` (with no window, and a place kept as maximised) and `away` (hidden before the first frame, which minimises it).
// `minimize` goes through what a minimise by the person does with `minimizeHides` off and on, and a closing set while the app runs; on Wayland,
// which tells of no minimise, every point says that nothing was hidden. `keys` is for a person at the computer: with `minimizeHides` on it says
// what became of each minimise made in 3 minutes, shows the window again 2 seconds later, and quits. `tabs` is for a window manager of X11
// that stacks windows in tabs (i3 with `workspace_layout tabbed`), whose command `CANEY_DESKTOP_LIFE_WM` names: with `minimizeHides` on, a
// window that is only out of sight there, which GTK calls minimised, is to be left.
// Where it cannot run it says so and ends with exit code 3.
// ignore_for_file: implementation_imports
import 'dart:async';
import 'dart:io';
import 'dart:ui' show AppExitResponse, AppExitType, PlatformDispatcher;

import 'package:caney/caney.dart';
import 'package:caney/src/main_view.dart';
import 'package:caney/src/windows/app_life.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart' show ServicesBinding;
import 'package:flutter/widgets.dart';

import 'life_window.dart';

const lifeTitle = 'caney life main';

/// The main window of the start [how], and its places.
(MainWindow, WindowPlaces?) lifeMain(String folder, String how) {
  final minimizes = how == 'minimize' || how == 'keys';
  if (!Platform.isWindows &&
      !Platform.isLinux &&
      !(Platform.isMacOS && minimizes)) {
    const why =
        'This start knows the windows of Windows and Linux alone; minimize and keys, of macOS too.';
    stderr.writeln(why);
    File('$folder/life.txt').writeAsStringSync('FAIL: $why\n');
    exit(3);
  }
  if (how == 'early') appLife.reachable.value = true;
  final kept = how == 'kept';
  if (kept) {
    File('$folder/places.json').writeAsStringSync(
      '{"main":{"size":[600,450],"at":[80,80],"maximized":true},"windows":{}}',
    );
  }
  return (
    MainWindow(
      size: const Size(500, 400),
      title: lifeTitle,
      startShown: how != 'none' && how != 'kept',
      closing: how == 'minimize' ? MainClosing.quits : MainClosing.hides,
      minimizeHides: how == 'keys',
      lastWork: () => _last(),
    ),
    kept ? WindowPlaces(fileLayoutStore('$folder/places.json')) : null,
  );
}

Widget lifeApp(String how) => Directionality(
  textDirection: TextDirection.ltr,
  child: Builder(
    builder: (context) {
      _windows = AppWindows.of(context);
      if (how == 'early' || how == 'away') _windows.main!.hide();
      return const ColoredBox(color: Color(0xFF204060));
    },
  ),
);

late AppWindows _windows;
late Future<void> Function() _last;

/// Runs from the start on, which was as [how] says.
Future<void> runLifeCheck(String folder, String how) async {
  final background = how == 'none' || how == 'early' || how == 'kept';
  final said = File('$folder/life.txt')..writeAsStringSync('');
  void say(String point, bool held, [Object? more]) => said.writeAsStringSync(
    '${held ? 'ok' : 'FAIL'}: $point${more == null ? '' : ' ($more)'}\n',
    mode: FileMode.append,
    flush: true,
  );
  // macOS animates each way to the Dock and back.
  Future<void> wait([int? ms]) => Future<void>.delayed(
    Duration(milliseconds: ms ?? (Platform.isMacOS ? 6000 : 900)),
  );

  var ran = 0;
  _last = () async {
    ran++;
    await wait(1200);
    say('the app\'s last work was waited for, once', ran == 1);
  };
  if (how == 'minimize') return _minimizes(say, wait);
  if (how == 'tabs') return _tabs(say, wait);
  if (how == 'keys') return _keys(said);
  if (how == 'away') {
    await SchedulerBinding.instance.endOfFrame;
    final native = LifeWindow(lifeTitle, dartMainView!);
    var seen = 0;
    final since = Stopwatch()..start();
    while (since.elapsedMilliseconds < 2500) {
      if (native.visible && !native.minimized!) seen++;
      await wait(5);
    }
    say(
      'hidden before its first frame and out of reach, it is minimised and was never on the screen',
      seen == 0 && native.visible && native.minimized!,
      'seen: $seen',
    );
    _windows.main!.show();
    await wait();
    say('and shown', native.visible && !native.minimized!);
    say('the end: the app quits now', true);
    await quitApp();
    return;
  }
  if (how == 'refused') {
    await wait(1500);
    var refuses = true, asked = 0;
    AppLifecycleListener(
      onExitRequested: () async {
        asked++;
        return refuses ? AppExitResponse.cancel : AppExitResponse.exit;
      },
    );
    for (var i = 1; i <= 2; i++) {
      final answer = await ServicesBinding.instance
          .exitApplication(AppExitType.cancelable)
          .then((it) => it.name, onError: (Object error) => '$error');
      await wait(500);
      // Linux's engine takes one such call in the life of an app.
      say(
        'asked to end, $i: a refusal keeps the app, and nobody is asked twice',
        ran == 0 && asked <= i && (i == 2 || answer == 'cancel'),
        '$answer, asked: $asked',
      );
    }
    refuses = false;
    say('the end: the app quits now', true);
    // Windows answers a moment before the process is gone.
    unawaited(
      quitApp().then(
        (ends) => ends ? null : say('quitApp ends the app', false),
        onError: (Object error) => say('quitApp ends the app', false, error),
      ),
    );
    await wait(5000);
    return say('the app ended before this line', false);
  }
  if (how != 'kept') appLife.reachable.value = true;
  await wait(background ? 2500 : 1500);
  final main = _windows.main!;
  final native = LifeWindow(lifeTitle, dartMainView!);
  if (how == 'kept') {
    say('started with no window', !native.visible && !main.shown.value);
    await wait(9500);
    say(
      'out of reach it is minimised, and not put on the screen by its place',
      native.minimized! && !native.maximized && main.shown.value,
    );
    native.restore();
    await wait();
    say(
      'and maximised as the person takes it back',
      native.maximized && !native.minimized!,
    );
    say('the end: the app quits now', true);
    await quitApp();
    return;
  }
  if (background) {
    say('started with no window', !native.visible && !main.shown.value);
  } else {
    say('started with its window', native.visible);
    native.close();
    await wait();
    say(
      'closed by the person it is hidden, and the app goes on',
      !native.visible && !main.shown.value,
    );
  }
  say('nobody is said to look at the app', !_windows.attended.value);
  var frames = 0;
  final timer = Timer.periodic(const Duration(milliseconds: 50), (_) {
    SchedulerBinding.instance
      ..addPostFrameCallback((_) => frames++)
      ..scheduleFrame();
  });
  await wait(1000);
  timer.cancel();
  say('it still draws while it is hidden', frames > 5, frames);

  for (var i = 1; i <= 3; i++) {
    main.show();
    await wait(400);
    final there = native.visible;
    main.hide();
    await wait(400);
    say('shown and hidden, $i', there && !native.visible);
  }
  final since = Stopwatch()..start();
  final front = await main.raise();
  final took = since.elapsedMilliseconds;
  await wait(300);
  say(
    'raised: it is there, and in front as the answer says',
    native.visible && front == native.inFront,
    'in front: $front, after $took ms',
  );

  main.hide();
  await wait(300);
  appLife.reachable.value = false;
  await wait(600);
  say(
    'out of reach, the window is there again, minimised',
    native.visible && (native.minimized ?? true),
  );
  main.show();
  await wait(600);
  say('and shown', native.visible && !(native.minimized ?? false));
  main.hide();
  await wait(600);
  say(
    'out of reach it is minimised and not hidden',
    native.visible && main.shown.value && (native.minimized ?? true),
  );

  say('the end: the app quits now', true);
  unawaited(quitApp());
  unawaited(quitApp());
  await wait(9000);
  say('the app ended before this line', false);
}

Future<void> _minimizes(
  void Function(String point, bool held, [Object? more]) say,
  Future<void> Function([int ms]) wait,
) async {
  appLife.reachable.value = true;
  await wait(1500);
  final main = _windows.main!;
  final view = dartMainView!;
  final native = LifeWindow(lifeTitle, view);
  // Wayland tells nobody of a minimise.
  final told =
      !Platform.isLinux ||
      Platform.environment['GDK_BACKEND'] == 'x11' ||
      Platform.environment['WAYLAND_DISPLAY'] == null;
  // In a release build a Size does not print itself.
  String size() {
    final size = PlatformDispatcher.instance.view(id: view)!.physicalSize;
    return '${size.width.round()}x${size.height.round()}';
  }

  if (!told) {
    say(
      'Wayland tells of no minimise: where a point says hidden, nothing is',
      true,
    );
  }
  String seen() =>
      'visible: ${native.visible}, minimised: ${native.minimized}, shown: ${main.shown.value}'
      '${native.opaque ? '' : ', seen through'}';
  bool minimised() =>
      native.visible && (native.minimized ?? true) && main.shown.value;
  bool hidden() => !native.visible && !main.shown.value;
  bool gone() => told ? hidden() : minimised();
  bool back() =>
      native.visible &&
      !(native.minimized ?? false) &&
      native.opaque &&
      main.shown.value;
  Future<void> person() async {
    native.minimizeAsPerson();
    await wait();
  }

  Future<void> show() async {
    main.show();
    await wait();
  }

  await person();
  say('with minimizeHides off it is just minimised', minimised(), seen());
  await show();
  say('and shown', back(), seen());

  main.minimizeHides = true;
  final before = size();
  await person();
  say('with it on the person\'s minimise hides it', gone(), seen());
  await show();
  say(
    'and it comes back as large as it was',
    back() && size() == before,
    '${seen()}, $before then ${size()}',
  );

  // A Mac in a virtual machine says 12 to 40 seconds later that a large window was minimised.
  if (!Platform.isMacOS) {
    native.maximize();
    await wait();
    await person();
    say('maximised, it is hidden too', gone(), seen());
    await main.raise();
    await wait();
    say(
      'and raised it comes back maximised',
      // sway maximises no floating window, and there it was not hidden either.
      back() && (native.maximized || !told),
      '${seen()}, maximised: ${native.maximized}',
    );
  }

  main.minimize();
  await wait();
  say('the app\'s own minimize stays a minimise', minimised(), seen());
  await show();
  main
    ..minimize()
    ..show();
  await wait();
  say(
    'minimised by the app and shown at once, it stays on the screen',
    back(),
    seen(),
  );
  if (Platform.isMacOS) {
    // While the Dock still draws the minimise.
    native.minimizeAsPerson();
    await main.raise();
    await wait(2000);
    say(
      'raised at once after the person\'s minimise, it stays on the screen',
      back(),
      seen(),
    );
    await show();
  }
  if (Platform.isWindows) {
    native.minimizeAsProgram();
    await wait();
    say(
      'a minimise by ShowWindow, with no command of the window\'s, stays one',
      minimised(),
      seen(),
    );
    await show();
  }

  appLife.reachable.value = false;
  await person();
  say('out of reach the person\'s minimise stays one', minimised(), seen());
  appLife.reachable.value = true;
  await wait();
  say('and it is hidden as the icon comes', gone(), seen());
  await show();
  say('and shown', back(), seen());

  main.hide();
  await wait();
  appLife.reachable.value = false;
  await wait();
  say('hidden and then out of reach, it is minimised', minimised(), seen());
  appLife.reachable.value = true;
  await wait();
  say('and is hidden again as the icon comes', gone(), seen());
  await show();

  main.minimizeHides = false;
  await person();
  say('set off again, it is just minimised', minimised(), seen());
  await show();

  // Hidden while minimised a window comes back from the Dock to go: what follows at once finds it on its way.
  if (Platform.isMacOS) {
    await person();
    main.hide();
    await wait();
    say('hidden while minimised, it goes', hidden(), seen());
    await show();
    say('and shown', back(), seen());
    await person();
    main
      ..hide()
      ..show()
      ..hide();
    await wait();
    say('hidden, shown and hidden at once, it stays away', hidden(), seen());
    await show();
    await person();
    main
      ..show()
      ..hide();
    await wait();
    say(
      'shown from the Dock and hidden at once, it stays away',
      hidden(),
      seen(),
    );
    await show();
    await person();
    main
      ..hide()
      ..show();
    await wait();
    say('hidden while minimised and shown at once, it comes', back(), seen());
    main.minimizeHides = true;
    main.minimize();
    await wait();
    main
      ..hide()
      ..minimize();
    await wait(9000);
    say(
      'hidden while minimised and minimised at once by the app, it stays minimised',
      minimised(),
      seen(),
    );
    await show();
    say('and shown', back(), seen());
    await person();
    say('and the person\'s next minimise hides it', gone(), seen());
    await show();
    main.minimizeHides = false;
  }

  main.closing = MainClosing.hides;
  native.close();
  await wait();
  say('set to hide, the next closing hides it', hidden(), seen());
  await show();
  say('and shown', back(), seen());
  main.closing = MainClosing.quits;
  say('the end: the app quits now', true);
  native.close();
  await wait(9000);
  say('the app ended before this line', false);
}

Future<void> _tabs(
  void Function(String point, bool held, [Object? more]) say,
  Future<void> Function([int ms]) wait,
) async {
  appLife.reachable.value = true;
  await wait(1500);
  final main = _windows.main!..minimizeHides = true;
  final native = LifeWindow(lifeTitle, dartMainView!);
  final command = Platform.environment['CANEY_DESKTOP_LIFE_WM']!;
  Future<void> tell(String what) async {
    final done = await Process.run(command, [what]);
    if (done.exitCode != 0) say('the window manager did: $what', false);
    await wait();
  }

  const it = '[title="^$lifeTitle\$"]';
  const other = '[title="^caney life other\$"]';
  String seen() =>
      'visible: ${native.visible}, said minimised: ${native.minimized}, shown: ${main.shown.value}';
  bool left() => native.visible && main.shown.value;

  _windows.open(
    WindowRequest(
      kind: 'other',
      title: 'caney life other',
      builder: (_) => const ColoredBox(color: Color(0xFF604020)),
    ),
  );
  await wait(2000);
  await tell('$other focus');
  say(
    'behind another in a tab, GTK calls it minimised',
    native.minimized!,
    seen(),
  );
  say('and it is left, not hidden', left(), seen());
  await tell('$it focus');
  say('in front again', left() && !native.minimized!, seen());
  await tell('workspace 2');
  say('on a workspace that is not shown it is left', left(), seen());
  await tell('workspace 1');
  await tell('$it move scratchpad');
  say('put in the scratchpad it is left', left(), seen());
  await tell('$it scratchpad show');
  say('and taken out, on the screen', left() && !native.minimized!, seen());
  say('the end: the app quits now', true);
  await quitApp();
}

Future<void> _keys(File said) async {
  appLife.reachable.value = true;
  final since = Stopwatch()..start();
  void say(String what) {
    final line = '${since.elapsed.inSeconds} s: $what';
    stdout.writeln(line);
    said.writeAsStringSync('$line\n', mode: FileMode.append, flush: true);
  }

  await Future<void>.delayed(const Duration(milliseconds: 1500));
  final main = _windows.main!;
  final native = LifeWindow(lifeTitle, dartMainView!);
  say('ready: minimise the window in each way');
  Stopwatch? away;
  while (since.elapsed < const Duration(minutes: 3)) {
    if (away == null && (!main.shown.value || (native.minimized ?? false))) {
      // A slow Mac tells of a minimise many seconds after the window is in the Dock.
      final patience = Stopwatch()..start();
      while (main.shown.value && patience.elapsed.inSeconds < 20) {
        await Future<void>.delayed(const Duration(milliseconds: 100));
      }
      say(main.shown.value ? 'minimised, and not hidden' : 'hidden');
      away = Stopwatch()..start();
    } else if (away != null && away.elapsed > const Duration(seconds: 2)) {
      main.show();
      await Future<void>.delayed(const Duration(milliseconds: 500));
      say('shown again');
      away = null;
    }
    await Future<void>.delayed(const Duration(milliseconds: 100));
  }
  say('the end: the app quits now');
  await quitApp();
}
