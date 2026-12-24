// The checks of notices the app runs on itself when CANEY_DESKTOP_NOTIFY names a folder (`tool/desktop_test/notify.ps1` runs it).
//
// Each toast is silent, titled "caney test", under an application id of the check's own (CANEY_DESKTOP_NOTIFY_ID), and taken away
// at once. What Windows holds is read back from its own history (`ToastNotificationHistory.GetHistoryWithId`), and the registry
// with `reg query`. For the click the app minimizes its main window, shows one toast, writes `click-ready.txt` and waits for
// `notify.ps1` to invoke the toast through UI Automation (no pointer, no key); where it cannot (a locked session draws no
// toast), the click is made as Windows makes it, through the delegate's proxy from a thread of the MTA, and a NOTE says so.
// The app also starts itself again with the environment it has, CANEY_TOAST_HANDLER included (`runNotifyChild`): the child shows
// and withdraws a notice, leaves one shown and ends; what it left is read back from the history after it ended.
// Each result is a line of `results.txt`: `PASS name`, `FAIL name: why` or `NOTE text`; `DONE` ends it and the app exits.
import 'dart:async';
import 'dart:ffi';
import 'dart:io';
import 'dart:ui' as ui;

// ignore_for_file: implementation_imports
import 'package:caney/notify.dart';
import 'package:caney/src/notify/win32_toasts.dart';
import 'package:caney/src/notify/windows_notifier.dart';
import 'package:flutter/widgets.dart' show WidgetsBinding;

import 'main.dart' show dartMainWindow;

final _user32 = DynamicLibrary.open('user32.dll');
final _isIconic = _user32
    .lookupFunction<Int32 Function(Pointer<Void>), int Function(Pointer<Void>)>(
      'IsIconic',
    );
final _showWindow = _user32
    .lookupFunction<
      Int32 Function(Pointer<Void>, Int32),
      int Function(Pointer<Void>, int)
    >('ShowWindow');
final _foreground = _user32
    .lookupFunction<Pointer<Void> Function(), Pointer<Void> Function()>(
      'GetForegroundWindow',
    );
final _kernel32 = DynamicLibrary.open('kernel32.dll');
final _getVariable = _kernel32
    .lookupFunction<
      Uint32 Function(Pointer<Uint16>, Pointer<Uint16>, Uint32),
      int Function(Pointer<Uint16>, Pointer<Uint16>, int)
    >('GetEnvironmentVariableW');
final _topLevelOf = DynamicLibrary.open('flutter_windows.dll')
    .lookupFunction<
      Pointer<Void> Function(Int64, Int64),
      Pointer<Void> Function(int, int)
    >('InternalFlutterWindows_WindowManager_GetTopLevelWindowHandle');

// IUnknown's AddRef and Release, each answering the count after it.
int _countCall(int object, int slot) {
  final pointer = Pointer<Pointer<Pointer<Void>>>.fromAddress(object);
  return pointer.value[slot]
      .cast<NativeFunction<Uint32 Function(Pointer<Void>)>>()
      .asFunction<int Function(Pointer<Void>)>()(pointer.cast());
}

/// The process's environment variable as it is now (`Platform.environment` is read once, at the start).
String? _variable(String name) {
  final wide = _wideBuffer(name.length + 1);
  final buffer = _wideBuffer(256);
  try {
    wide.asTypedList(name.length).setAll(0, name.codeUnits);
    final length = _getVariable(wide, buffer, 256);
    if (length == 0 || length >= 256) return null;
    return String.fromCharCodes(buffer.asTypedList(length));
  } finally {
    _free(wide);
    _free(buffer);
  }
}

final _ole32 = DynamicLibrary.open('ole32.dll');
final _alloc = _ole32
    .lookupFunction<
      Pointer<Void> Function(IntPtr),
      Pointer<Void> Function(int)
    >('CoTaskMemAlloc');
final _freeMemory = _ole32
    .lookupFunction<Void Function(Pointer<Void>), void Function(Pointer<Void>)>(
      'CoTaskMemFree',
    );
Pointer<Uint16> _wideBuffer(int units) {
  final memory = _alloc(units * 2).cast<Uint16>();
  memory.asTypedList(units).fillRange(0, units, 0);
  return memory;
}

void _free(Pointer<Uint16> memory) => _freeMemory(memory.cast());

/// The top-level window of the main view: of the views with a window, the one with the lowest id. With no view of the runner's the
/// engine still names a view 0 to Dart, with no window behind it.
Pointer<Void> _mainWindow() {
  final engine = ui.PlatformDispatcher.instance.engineId!;
  final views = [
    for (final view in ui.PlatformDispatcher.instance.views) view.viewId,
  ]..sort();
  for (final view in views) {
    final window = _topLevelOf(engine, view);
    if (window != nullptr) return window;
  }
  return nullptr;
}

/// A notifier made in `main()` before the first window, and what its `leave` was then.
({WindowsNotifier notifier, NotifyLeave leave}) notifierBeforeWindow() {
  final notifier = WindowsNotifier(
    Win32Toasts.instance,
    appName: 'caney test',
    appId: _appId,
    appIcon: _appIcon,
  );
  return (notifier: notifier, leave: notifier.leave.value);
}

/// The icon `notify.ps1` made for the check, or null.
String? get _appIcon => Platform.environment['CANEY_DESKTOP_NOTIFY_ICON'];

/// A string value of the id's key, read with `reg query`, or null when there is none.
String? _keyValue(String key, String name) {
  final result = Process.runSync('reg', ['query', 'HKCU\\$key', '/v', name]);
  if (result.exitCode != 0) return null;
  final line = RegExp(
    '^\\s*${RegExp.escape(name)}\\s+REG_SZ\\s+(.*)\$',
    multiLine: true,
  ).firstMatch('${result.stdout}');
  return line?.group(1)?.trimRight();
}

String get _appId =>
    Platform.environment['CANEY_DESKTOP_NOTIFY_ID'] ??
    'caney.test.desktop-check';

late File _results;
var _failed = 0;

void _line(String text) =>
    _results.writeAsStringSync('$text\n', mode: FileMode.append, flush: true);

void _check(String name, bool ok, [String why = '']) {
  if (!ok) _failed++;
  _line(ok ? 'PASS $name' : 'FAIL $name: $why');
}

bool _keyThere(String key) =>
    Process.runSync('reg', ['query', 'HKCU\\$key']).exitCode == 0;

Future<bool> _until(bool Function() done, Duration within) async {
  final end = DateTime.now().add(within);
  while (!done()) {
    if (DateTime.now().isAfter(end)) return false;
    await Future<void>.delayed(const Duration(milliseconds: 100));
  }
  return true;
}

/// Runs the checks and exits.
Future<void> runNotifyChecks(
  String folder,
  ({WindowsNotifier notifier, NotifyLeave leave}) early,
) async {
  _results = File('$folder\\results.txt');
  await WidgetsBinding.instance.endOfFrame;
  final appId = _appId;
  final toasts = Win32Toasts.instance;
  List<String> history() => [
    for (final toast in toasts.history(appId)) '${toast.group}/${toast.tag}',
  ];
  try {
    _check(
      'the id is not registered before the check',
      !_keyThere(appIdKey(appId)) && !_keyThere(appIdSettingsKey(appId)),
      'a key of $appId is there already',
    );
    final notifier = early.notifier;
    _line(
      'NOTE the main window is ${dartMainWindow ? 'made in Dart' : 'the runner\'s'}; '
      'leave before it was ${early.leave.name}',
    );
    _check(
      'leave is given before any show',
      notifier.leave.value == NotifyLeave.given,
      '${notifier.leave.value} ${toasts.unavailable}',
    );
    _check('ask answers given', await notifier.ask() == NotifyLeave.given);
    _check(
      'reading leave and asking write nothing',
      !_keyThere(appIdKey(appId)) && !_keyThere(appIdSettingsKey(appId)),
    );

    const first = AppNotice(
      id: 'one',
      title: 'caney test',
      body: 'first',
      silent: true,
    );
    _check('show', await notifier.show(first), '${notifier.lastProblem}');
    _check(
      'the id is registered by the first show',
      _keyThere(appIdKey(appId)),
    );
    final icon = _appIcon;
    if (icon != null) {
      final written = _keyValue(appIdKey(appId), 'IconUri');
      _check(
        'the first show writes IconUri beside DisplayName',
        written == icon &&
            _keyValue(appIdKey(appId), 'DisplayName') == 'caney test',
        'IconUri $written, DisplayName ${_keyValue(appIdKey(appId), 'DisplayName')}',
      );
    }
    _check(
      'the history holds the toast',
      history().toString() == '[caney/one]',
      '${history()}',
    );
    _check(
      'the same id replaces it',
      await notifier.show(
            const AppNotice(
              id: 'one',
              title: 'caney test',
              body: 'second',
              silent: true,
            ),
          ) &&
          history().toString() == '[caney/one]',
      '${history()} ${notifier.lastProblem}',
    );
    _check(
      'text of any kind is shown',
      await notifier.show(
        const AppNotice(
          id: 'two',
          title: 'caney test <&>"\'',
          body: 'a\u0001b\uD800c]]>',
          silent: true,
        ),
      ),
      '${notifier.lastProblem}',
    );
    _check(
      'the history holds both',
      (history()..sort()).toString() == '[caney/one, caney/two]',
      '${history()}',
    );
    notifier.withdraw('two');
    notifier.withdraw('one');
    _check(
      'withdraw takes each away',
      await _until(() => history().isEmpty, const Duration(seconds: 5)),
      '${history()}',
    );

    // The click, while the main window is minimized.
    final window = _mainWindow();
    _showWindow(window, 6); // SW_MINIMIZE
    await _until(() => _isIconic(window) != 0, const Duration(seconds: 5));
    _check('the main window is minimized', _isIconic(window) != 0);
    final opened = <String>[];
    final listening = notifier.opened.listen(opened.add);
    _check(
      'show the toast to click',
      await notifier.show(
        const AppNotice(
          id: 'click',
          title: 'caney test',
          body: 'click',
          silent: true,
        ),
      ),
      '${notifier.lastProblem}',
    );
    File('$folder\\click-ready.txt').writeAsStringSync('ready');
    final byPerson = await _until(
      () => opened.isNotEmpty || File('$folder\\click-done.txt').existsSync(),
      const Duration(seconds: 30),
    );
    final said = File('$folder\\click-done.txt').existsSync()
        ? File('$folder\\click-done.txt').readAsStringSync().trim()
        : 'no answer from notify.ps1';
    await _until(() => opened.isNotEmpty, const Duration(seconds: 5));
    if (byPerson && opened.isNotEmpty) {
      _line('NOTE the click came from Windows: $said');
    } else {
      _line(
        'NOTE Windows raised no click ($said): the click is made through the delegate\'s proxy from a thread of the MTA',
      );
      // ignore: invalid_use_of_visible_for_testing_member
      final answered = await toasts.activateFromMta();
      _check('the proxy answers S_OK', answered == 1, '$answered');
    }
    await _until(() => opened.isNotEmpty, const Duration(seconds: 5));
    _check(
      'opened gives the id once',
      opened.toString() == '[click]',
      '$opened',
    );
    _check(
      'the main window is restored before the id is given',
      _isIconic(window) == 0,
    );
    _line(
      'NOTE the main window ${_foreground() == window ? 'is' : 'is not'} the foreground window',
    );
    await listening.cancel();
    notifier.withdraw('click');

    await _child(folder, appId, history);

    // A live notifier registers the id again after forget.
    _check(
      'show again',
      await notifier.show(
        const AppNotice(id: 'again', title: 'caney test', silent: true),
      ),
      '${notifier.lastProblem}',
    );
    // ignore: invalid_use_of_visible_for_testing_member
    final kept = toasts.notifierObject(appId);
    final counted = kept == 0 ? 0 : _countCall(kept, 1);
    AppNotifier.forget(appName: 'caney test', appId: appId);
    final after = kept == 0 ? -1 : _countCall(kept, 2);
    _check(
      'forget lets go of the ToastNotifier it kept for the id',
      kept != 0 && after == counted - 2,
      'held $kept, count $counted with ours, $after after forget and ours',
    );
    _check(
      'forget takes the toasts away',
      await _until(() => history().isEmpty, const Duration(seconds: 5)),
      '${history()}',
    );
    _check(
      'a live notifier shows after forget',
      await notifier.show(
        const AppNotice(id: 'again', title: 'caney test', silent: true),
      ),
      '${notifier.lastProblem}',
    );
    _check('and registers the id again', _keyThere(appIdKey(appId)), 'no key');

    await notifier.show(
      const AppNotice(id: 'left', title: 'caney test', silent: true),
    );
    notifier.dispose();
    _check(
      'dispose takes away what it showed',
      await _until(() => history().isEmpty, const Duration(seconds: 5)),
      '${history()}',
    );
    _check(
      'Windows keeps a record of the id once it has shown a toast',
      _keyThere(appIdSettingsKey(appId)),
    );
    AppNotifier.forget(appName: 'caney test', appId: appId);
    _check(
      'forget removes the key and Windows\' record',
      !_keyThere(appIdKey(appId)) && !_keyThere(appIdSettingsKey(appId)),
    );
    if (icon != null) {
      _check(
        'forget takes IconUri away with the key',
        _keyValue(appIdKey(appId), 'IconUri') == null,
      );
      // An installer's icon stays while its file is there, and gives way once it is gone.
      final installers = Platform.resolvedExecutable;
      const gone = r'C:\Program Files\caney test\gone.png';
      for (final (there, expected, name) in [
        (installers, installers, 'an IconUri an installer wrote stays'),
        (gone, icon, 'one whose file is gone gives way to the app\'s'),
      ]) {
        Process.runSync('reg', [
          'add',
          'HKCU\\${appIdKey(appId)}',
          '/v',
          'IconUri',
          '/t',
          'REG_SZ',
          '/d',
          there,
          '/f',
        ]);
        final again = WindowsNotifier(
          Win32Toasts.instance,
          appName: 'caney test',
          appId: appId,
          appIcon: icon,
        );
        final shown = await again.show(
          const AppNotice(id: 'installer', title: 'caney test', silent: true),
        );
        final now = _keyValue(appIdKey(appId), 'IconUri');
        _check(
          name,
          shown && now == expected,
          '$shown ${again.lastProblem} $now',
        );
        again.dispose();
      }
      AppNotifier.forget(appName: 'caney test', appId: appId);
      _check(
        'and forget takes it away too',
        !_keyThere(appIdKey(appId)) && !_keyThere(appIdSettingsKey(appId)),
      );
    }
  } catch (error, stack) {
    _check('the checks ran to the end', false, '$error\n$stack');
  }
  _line('DONE $_failed failed');
  exit(0);
}

// The app started again by itself with the environment it has, CANEY_TOAST_HANDLER included, which names this process's delegate.
Future<void> _child(
  String folder,
  String appId,
  List<String> Function() history,
) async {
  final handler = _variable(toastHandlerVariable);
  _check(
    'the delegate is named in the environment',
    handler != null,
    'no $toastHandlerVariable',
  );
  final childFolder = Directory('$folder\\child')..createSync();
  final child = await Process.start(
    Platform.resolvedExecutable,
    const [],
    environment: {
      ...Platform.environment,
      'CANEY_DESKTOP_NOTIFY': childFolder.path,
      'CANEY_DESKTOP_NOTIFY_CHILD': '1',
      toastHandlerVariable: ?handler,
    },
    includeParentEnvironment: false,
  );
  final code = await child.exitCode.timeout(
    const Duration(seconds: 60),
    onTimeout: () {
      child.kill();
      return -1;
    },
  );
  final lines = File('${childFolder.path}\\results.txt').existsSync()
      ? File('${childFolder.path}\\results.txt').readAsLinesSync()
      : const <String>[];
  for (final line in lines) {
    _line('NOTE child: $line');
  }
  _check(
    'a child started with this environment shows and withdraws a notice, and ends with exit code 0',
    code == 0 &&
        lines.isNotEmpty &&
        lines.last == 'DONE 0 failed' &&
        !lines.any((line) => line.startsWith('FAIL')),
    'exit code 0x${(code & 0xFFFFFFFF).toRadixString(16)}',
  );
  _check(
    'a notice left by an app that ended without dispose stays in the notification centre',
    history().contains('caney/child-left'),
    '${history()}',
  );
}

/// The child's checks: shows and withdraws a notice, leaves one shown, and exits without dispose.
Future<void> runNotifyChild(String folder) async {
  _results = File('$folder\\results.txt');
  await WidgetsBinding.instance.endOfFrame;
  final appId = _appId;
  final toasts = Win32Toasts.instance;
  List<String> history() => [
    for (final toast in toasts.history(appId)) '${toast.group}/${toast.tag}',
  ];
  try {
    final notifier = WindowsNotifier(
      toasts,
      appName: 'caney test',
      appId: appId,
    );
    _check(
      'the child shows',
      await notifier.show(
        const AppNotice(id: 'child', title: 'caney test', silent: true),
      ),
      '${notifier.lastProblem}',
    );
    _check(
      'the history holds it',
      history().contains('caney/child'),
      '${history()}',
    );
    notifier.withdraw('child');
    _check(
      'the child withdraws it',
      await _until(
        () => !history().contains('caney/child'),
        const Duration(seconds: 5),
      ),
      '${history()}',
    );
    _check(
      'the child leaves one shown',
      await notifier.show(
        const AppNotice(id: 'child-left', title: 'caney test', silent: true),
      ),
      '${notifier.lastProblem}',
    );
  } catch (error, stack) {
    _check('the child\'s checks ran to the end', false, '$error\n$stack');
  }
  _line('DONE $_failed failed');
  exit(0);
}
