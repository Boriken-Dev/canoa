// With CANEY_DESKTOP_PERSON set to a folder: what the app is told as the person locks the screen, or puts the computer to sleep, and comes
// back (`tool/desktop_test/person.ps1`, Windows). The window says what to do; `heard.txt` in the folder gets a line for each thing that
// happened, with the time before it:
//
//   ready
//   reach IDLE LOCK SLEEP                  at the start, and after each word about the lock or the sleep
//   untouched MS session locked|unlocked   each second: `untouchedFor`, "-" where it cannot tell, and what Windows says of the session
//   told EVENT                             from `personHere.events`
//   called away REASON | called back       by a `WhenAway` with no time of its own
//   clipboard read|refused|private|unanswered
//                                          how `readClipboard` answered at the start, and at once and 3 s after a lock and an unlocking.
//                                          It is asked for no kind, so no content is read, and nothing is written.
//   part sleep                             the lock is done with, now the sleep (CANEY_DESKTOP_PERSON_SLEEP)
//
// It ends once `alive`, which the script holds open, is let go, however the script ended.
//
// CANEY_DESKTOP_PERSON_PLAY=lock|sleep: nobody is there. In place of Windows the app posts the messages of a lock, and of a sleep, to caney's
// hidden windows in this process, each twice.
// ignore_for_file: implementation_imports
import 'dart:async';
import 'dart:ffi';
import 'dart:io';

import 'package:caney/caney.dart';
import 'package:caney/src/presence/flutter_touches.dart';
import 'package:caney/src/windows/session_lock.dart';
import 'package:flutter/widgets.dart';

late final String _folder;
final _says = ValueNotifier('The app starts.');
final _sleep = Platform.environment['CANEY_DESKTOP_PERSON_SLEEP'] != null;
final _play = Platform.environment['CANEY_DESKTOP_PERSON_PLAY'];

const _lockText =
    'Press Windows+L.\nWait ten seconds.\nUnlock, and move the mouse.';
const _sleepText =
    'Now put the computer to sleep: Start, Power, Sleep.\n'
    'Wait ten seconds, wake it, unlock it, and move the mouse.';

void _write(String line) => File('$_folder/heard.txt').writeAsStringSync(
  '${DateTime.now().toIso8601String()} $line\n',
  mode: FileMode.append,
  flush: true,
);

Widget _app() => WhenAway(
  after: null,
  onAway: (reason) => _write('called away ${reason.name}'),
  onBack: () => _write('called back'),
  child: ColoredBox(
    color: const Color(0xFF204060),
    child: Center(
      child: Padding(
        padding: const EdgeInsets.all(24),
        child: ValueListenableBuilder(
          valueListenable: _says,
          builder: (context, says, _) => Text(
            says,
            textDirection: TextDirection.ltr,
            style: const TextStyle(fontSize: 26, color: Color(0xFFFFFFFF)),
          ),
        ),
      ),
    ),
  ),
);

Future<void> _reach() async {
  final reach = await personHere.reach();
  _write('reach ${reach.idle.name} ${reach.lock} ${reach.sleep}');
}

Future<void> _clipboard() async {
  final answer = await readClipboard(
    WidgetsBinding.instance.rootElement!,
    kinds: const {},
  );
  _write(
    'clipboard ${switch (answer) {
      ClipboardRead() => 'read',
      ClipboardRefused() => 'refused',
      ClipboardIsPrivate() => 'private',
      ClipboardUnanswered() => 'unanswered',
    }}',
  );
}

void _told(PersonEvent event) {
  _write('told ${event.name}');
  unawaited(_reach());
  switch (event) {
    case PersonEvent.locked || PersonEvent.unlocked:
      unawaited(_clipboard());
      Timer(const Duration(seconds: 3), _clipboard);
      if (event == PersonEvent.locked) {
        _says.value = 'The app was told of the lock.';
      } else {
        _says.value = 'Thank you. Move the mouse once more.';
        if (_sleep) Timer(const Duration(seconds: 10), _sleepPart);
      }
    case PersonEvent.sleeping:
      _says.value = 'The app was told of the sleep.';
    case PersonEvent.woke:
      _says.value = 'Thank you. Move the mouse once more.';
  }
}

bool _asleepPart = false;
void _sleepPart() {
  if (_asleepPart) return;
  _asleepPart = true;
  _write('part sleep');
  _says.value = _sleepText;
  if (_play == 'sleep') unawaited(_playSleep());
}

void runPersonCheck(String folder) {
  _folder = folder;
  // Before the widget listens: a line `told` comes before what it brought about.
  personHere.events.listen(_told);
  WindowsHost.run(_app());
  WidgetsBinding.instance.addPostFrameCallback((_) async {
    await _reach();
    await _clipboard();
    _says.value = _lockText;
    _write('ready');
    if (_play != null) unawaited(_playLock());
    final session = WindowsSessionLock();
    Timer.periodic(const Duration(seconds: 1), (_) async {
      if (_released()) exit(0);
      final untouched = await personHere.untouchedFor();
      _write(
        'untouched ${untouched?.inMilliseconds ?? '-'} '
        'session ${session.locked ? 'locked' : 'unlocked'}',
      );
    });
  });
}

/// Whether the script has let its file go.
bool _released() {
  try {
    File('$_folder/alive').openSync(mode: FileMode.append).closeSync();
    return true;
  } on FileSystemException {
    return !Directory(_folder).existsSync();
  }
}

Future<void> _playLock() async {
  await Future<void>.delayed(const Duration(seconds: 3));
  _post(_sessionChange, 7);
  await Future<void>.delayed(const Duration(seconds: 6));
  _post(_sessionChange, 8);
}

Future<void> _playSleep() async {
  await Future<void>.delayed(const Duration(seconds: 2));
  _post(_powerBroadcast, 4);
  await Future<void>.delayed(const Duration(seconds: 2));
  _post(_powerBroadcast, 0x12);
  _post(_powerBroadcast, 7);
  await Future<void>.delayed(const Duration(seconds: 2));
  // As a key in the app's window would.
  appTouches.touched();
}

// WM_WTSSESSION_CHANGE, WM_POWERBROADCAST.
const _sessionChange = 0x02B1, _powerBroadcast = 0x0218;

/// Posts a message twice to every message-only window of this process that is of the class `Message`, as caney's are.
void _post(int message, int wParam) {
  final user = DynamicLibrary.open('user32.dll');
  final find = user
      .lookupFunction<
        IntPtr Function(IntPtr, IntPtr, Pointer<Uint16>, Pointer<Void>),
        int Function(int, int, Pointer<Uint16>, Pointer<Void>)
      >('FindWindowExW');
  final processOf = user
      .lookupFunction<
        Uint32 Function(IntPtr, Pointer<Uint32>),
        int Function(int, Pointer<Uint32>)
      >('GetWindowThreadProcessId');
  final post = user
      .lookupFunction<
        Int32 Function(IntPtr, Uint32, UintPtr, IntPtr),
        int Function(int, int, int, int)
      >('PostMessageW');
  final allocate = DynamicLibrary.open('ole32.dll')
      .lookupFunction<
        Pointer<Void> Function(IntPtr),
        Pointer<Void> Function(int)
      >('CoTaskMemAlloc');
  // For as long as the app runs: it is a check's.
  final memory = allocate(32);
  const name = 'Message';
  memory.cast<Uint16>().asTypedList(name.length + 1)
    ..setAll(0, name.codeUnits)
    ..[name.length] = 0;
  final process = Pointer<Uint32>.fromAddress(memory.address + 24);
  // HWND_MESSAGE.
  const messageOnly = -3;
  for (
    var window = find(messageOnly, 0, memory.cast(), nullptr);
    window != 0;
    window = find(messageOnly, window, memory.cast(), nullptr)
  ) {
    processOf(window, process);
    if (process.value != pid) continue;
    post(window, message, wParam, 0);
    post(window, message, wParam, 0);
  }
}
