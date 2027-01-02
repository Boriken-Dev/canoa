// An app in the tray, whole: `CANEY_DESKTOP_TRAY` names a folder, which is also the key of its one place, and `tray.txt` there says, a line
// each, what the app heard. A start with `--background` shows no window. A later start hands its words over and ends with exit code 7, one that
// got no answer with 8, and says so in `second-PID.txt`. With `CANEY_DESKTOP_NO_TRAY` it puts nothing in the tray, and is told that its icon is
// there. A start with `quit` among its words has the running app quit; with `slow` among them its last work takes 3 seconds, and 10 with
// `slower`. `times-PID.txt` has the time of each line, of the start itself and of each `take()` that was answered.
// With `CANEY_DESKTOP_MINIMIZE` a minimise by the person hides the window, and a later start with one of these words does that in
// place of raising it: `own` minimises it as the app, `off` and `on` set `minimizeHides`, `notice` shows a silent notice whose click
// raises it. On Windows it then also writes what its window is told of a minimise and of a change of size (`heard ...`), by which
// `minimize.ps1` knows that a click or a key arrived.
// ignore_for_file: implementation_imports
import 'dart:async';
import 'dart:ffi' show Pointer;
import 'dart:io';

import 'package:caney/caney.dart';
import 'package:caney/src/files/win32_files.dart' show topLevelWindowOf;
import 'package:caney/src/windows/app_life.dart';
import 'package:caney/src/windows/win32_procedure.dart';
import 'package:flutter/widgets.dart';

const trayTitle = 'caney tray main';

var _count = 0;
var _last = 200;
AppTray? _tray;
AppNotifier? _notices;

Future<void> runTrayCheck(String folder, List<String> args) async {
  void write(String file, String line) =>
      File('$folder/$file').writeAsStringSync('$line\n', mode: FileMode.append);
  void time(String line) =>
      write('times-$pid.txt', '${DateTime.now().toIso8601String()} $line');
  void say(String line) {
    time(line);
    // Two apps that append at the same moment write over each other; and a file that is locked itself could not be read meanwhile.
    final turn = File('$folder/tray.lock').openSync(mode: FileMode.append)
      ..lockSync(FileLock.blockingExclusive);
    write('tray.txt', line);
    turn.closeSync();
  }

  time('asks');
  // A file for each, since two that append to one at the same moment write over each other.
  Never end(String line, int code) {
    time(line);
    write('second-$pid.txt', line);
    exit(code);
  }

  final OneAppFirst first;
  switch (await OneApp.claim(
    app: 'dev.caney.desktop_test',
    key: folder,
    args: args,
  )) {
    case final OneAppFirst answer:
      first = answer;
    case OneAppHandedOver():
      end('handed over', 7);
    case OneAppNotAnswering(:final why):
      end(why.name, 8);
    case OneAppUnguarded(:final why):
      end('unguarded: $why', 9);
  }
  say('first $pid');

  final background = args.contains('--background');
  final minimizes = Platform.environment.containsKey('CANEY_DESKTOP_MINIMIZE');
  final built = Completer<AppWindows>();
  var view = 0;
  ProcedureBefore? hears;
  WindowsHost.run(
    Directionality(
      textDirection: TextDirection.ltr,
      child: Builder(
        builder: (context) {
          view = View.of(context).viewId;
          if (!built.isCompleted) built.complete(AppWindows.of(context));
          return const ColoredBox(color: Color(0xFF205030));
        },
      ),
    ),
    mainWindow: MainWindow(
      size: const Size(500, 400),
      title: trayTitle,
      startShown: !background,
      closing: MainClosing.hides,
      minimizeHides: minimizes,
      lastWork: () async {
        hears?.end();
        // A toast outlives the app, and its application id stays on the computer.
        if (_notices != null) {
          _notices!.dispose();
          AppNotifier.forget(appName: _noticeName);
        }
        say('last work');
        await Future<void>.delayed(Duration(milliseconds: _last));
        say('last work done');
      },
    ),
  );
  // Not the end of a frame: the first may end before there is a widget.
  final main = (await built.future).main!;
  main.shown.addListener(() => say('window ${main.shown.value}'));
  if (minimizes && Platform.isWindows) hears = _hearMinimizes(view, say);

  Future<void> raise(String why) async =>
      say('$why, in front: ${await main.raise()}');
  first.starts.listen((start) async {
    say(
      'start ${start.args.join('|')} in ${start.folder}, token: ${start.token != null}',
    );
    final holds = await start.take();
    time('took ${start.args.join('|')}: $holds');
    if (!holds) return say('withdrawn');
    if (start.args.contains('slow')) _last = 3000;
    if (start.args.contains('slower')) _last = 10000;
    if (start.args.contains('quit')) return unawaited(quitApp());
    if (start.args.contains('own')) return main.minimize();
    if (start.args.contains('off') || start.args.contains('on')) {
      main.minimizeHides = start.args.contains('on');
      return say('minimizeHides ${main.minimizeHides}');
    }
    if (start.args.contains('notice')) {
      var notices = _notices;
      if (notices == null) {
        notices = _notices = AppNotifier(appName: _noticeName);
        notices.opened.listen((_) => unawaited(raise('notice chosen')));
      }
      const notice = AppNotice(id: 'round', title: 'caney', silent: true);
      return say('notice ${await notices.show(notice)}');
    }
    unawaited(raise('raised by a start'));
  });

  if (Platform.environment.containsKey('CANEY_DESKTOP_NO_TRAY')) {
    appLife.reachable.value = true;
    return say('ready');
  }
  final tray = _tray = await AppTray.show(
    look: _look(),
    menu: () {
      time('menu asked for');
      return [
        TrayItem(
          'Open ($_count)',
          onPressed: () => unawaited(raise('menu open')),
        ),
        TrayItem(
          'Count & go',
          checked: _count.isOdd,
          onPressed: () {
            _count++;
            say('count $_count');
            _tray?.update(_look());
          },
        ),
        const TrayItem.divider(),
        TrayItem(
          'More',
          children: [
            TrayItem('Hide', onPressed: main.hide),
            const TrayItem('Off', enabled: false),
          ],
        ),
        const TrayItem('Quit', onPressed: quitApp),
      ];
    },
    onOpen: () => unawaited(raise('icon clicked')),
  );
  say('tray ${tray.state.value.name}');
  tray.state.addListener(() => say('tray ${tray.state.value.name}'));
  say('ready');
}

const _noticeName = 'caney desktop round';

// Hears the window of [view] before caney does, and lets every message through.
ProcedureBefore _hearMinimizes(int view, void Function(String) say) =>
    ProcedureBefore(Pointer.fromAddress(topLevelWindowOf(view)), (
      message,
      wParam,
      _,
    ) {
      // WM_SYSCOMMAND of SC_MINIMIZE; the low four bits of a command are Windows' own.
      if (message == 0x112 && wParam & 0xFFF0 == 0xF020) {
        say('heard command minimize');
      }
      // WM_SIZE: SIZE_RESTORED, SIZE_MINIMIZED, SIZE_MAXIMIZED.
      if (message == 0x05 && wParam < 3) {
        say(
          'heard size ${const ['restored', 'minimised', 'maximised'][wParam]}',
        );
      }
      return null;
    });

// A colour to be found on a picture of the screen: red, then green, in turns.
TrayLook _look() {
  final colour = _count.isEven
      ? const Color(0xFFFF0000)
      : const Color(0xFF00C000);
  return TrayLook(
    tooltip: 'caney test, $_count',
    paint: (canvas, size, bar) =>
        canvas.drawRect(Offset.zero & size, Paint()..color = colour),
  );
}
