// Windows that ask before they close, on Windows: `CANEY_DESKTOP_CLOSE` names a folder, and `close.txt` there says each point that held.
// A close is WM_CLOSE posted to the window, as its title bar's button and Alt+F4 do. The app ends with the last one.
import 'dart:ffi' hide Size;
import 'dart:io';

import 'package:caney/caney.dart';
import 'package:flutter/widgets.dart';

typedef _FindC = IntPtr Function(Pointer<Uint16>, Pointer<Uint16>);
typedef _Find = int Function(Pointer<Uint16>, Pointer<Uint16>);
typedef _PostC = Int32 Function(IntPtr, Uint32, IntPtr, IntPtr);
typedef _Post = int Function(int, int, int, int);

final _user32 = DynamicLibrary.open('user32.dll');
final _find = _user32.lookupFunction<_FindC, _Find>('FindWindowW');
final _post = _user32.lookupFunction<_PostC, _Post>('PostMessageW');

final _asked = <String>[];
final _answers = <String, bool>{'main': false, 'window': false};
late AppWindows _windows;

final _alloc = DynamicLibrary.open('ole32.dll')
    .lookupFunction<
      Pointer<Uint16> Function(IntPtr),
      Pointer<Uint16> Function(int)
    >('CoTaskMemAlloc');

// A few titles in a program that ends: what they take is not given back.
int _windowNamed(String title) {
  final text = _alloc((title.length + 1) * 2);
  text.asTypedList(title.length + 1)
    ..setAll(0, title.codeUnits)
    ..[title.length] = 0;
  return _find(nullptr, text);
}

Widget closeApp() =>
    Directionality(textDirection: TextDirection.ltr, child: _guard('main'));

Widget _guard(String name) => CloseGuard(
  holds: () => true,
  ask: (_) async {
    _asked.add(name);
    await Future<void>.delayed(const Duration(milliseconds: 200));
    return _answers[name]!;
  },
  child: Builder(
    builder: (context) {
      if (name == 'main') _windows = AppWindows.of(context);
      return const ColoredBox(color: Color(0xFF204060));
    },
  ),
);

/// Runs once the first frame is drawn. [main] is the title of the main window, [dartMain] whether Dart made it.
Future<void> runCloseCheck(
  String folder, {
  required String main,
  required bool dartMain,
}) async {
  final said = File('$folder/close.txt')..writeAsStringSync('');
  void say(String point, bool held) => said.writeAsStringSync(
    '${held ? 'ok' : 'FAIL'}: $point (asked $_asked)\n',
    mode: FileMode.append,
    flush: true,
  );
  Future<void> wait([int ms = 900]) =>
      Future<void>.delayed(Duration(milliseconds: ms));
  void close(String title) => _post(_windowNamed(title), 0x0010, 0, 0);

  await wait(2500);
  final windows = _windows;
  AppWindowHandle open() => windows.open(
    WindowRequest(
      kind: 'close',
      title: 'caney close second',
      size: const Size(400, 300),
      builder: (_) => _guard('window'),
    ),
  )!;
  var second = open();
  await wait(1500);

  close('caney close second');
  close('caney close second');
  await wait();
  say(
    'a second window asks once and stays',
    _asked.join() == 'window' && !second.isClosed,
  );
  _asked.clear();
  _answers['window'] = true;
  close('caney close second');
  await wait();
  say('it goes when the person says so', second.isClosed);
  say('its native window is gone', _windowNamed('caney close second') == 0);

  _asked.clear();
  second = open();
  await wait(1500);
  second.close();
  await wait();
  say('the app closes it unasked', _asked.isEmpty && second.isClosed);

  if (dartMain) {
    second = open();
    await wait(1500);
    _answers['main'] = true;
    _answers['window'] = false;
    close(main);
    await wait(1500);
    say(
      'the main window asks for every window, and one refusal keeps all',
      _asked.join(' ') == 'main window' &&
          !second.isClosed &&
          _windowNamed(main) != 0,
    );
    second.close();
    await wait();
  }

  _asked.clear();
  _answers['main'] = false;
  close(main);
  await wait();
  say(
    'the main window asks and stays',
    _asked.join() == 'main' && _windowNamed(main) != 0,
  );
  say('the end: the main window closes now', true);
  _answers['main'] = true;
  close(main);
  await wait(4000);
  say('the app ended before this line', false);
}
