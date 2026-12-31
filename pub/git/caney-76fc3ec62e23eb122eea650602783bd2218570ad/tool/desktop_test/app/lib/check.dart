// The checks the app runs on itself when CANEY_DESKTOP_CHECK names a folder, with no mouse and no keyboard of the person's:
//
// - drops: the IDropTarget registered on each window (its `OleDropTargetInterface` property) is called in this process, on this
//   thread, with a data object the shell makes for real files (SHCreateDataObject); then, for the drops "from another process",
//   the target is marshalled into the folder and `check.ps1` calls it through COM from its own process, which reaches this one
//   through the window's message loop;
// - pastes: the clipboard is filled here, and Ctrl+V or Shift+Insert is posted to the view's window as WM_KEYDOWN and WM_KEYUP, with
//   the thread's keyboard state saying which modifier is down.
//
// The clipboard is a stand-in that holds the formats in memory, for the areas and for the field, whose own paste asks the engine: the
// person's clipboard is neither read nor changed. The keys, the area and the field are the app's own all the same. With
// CANEY_DESKTOP_PASTES=system the pastes go through the system's clipboard (`check.ps1 -Clipboard`). A line `MODE stand-in` or
// `MODE system` says which it was. No line says what was pasted, only how much: it might be the person's.
//
// The focus is kept while the windows are behind others (FocusLifecyclePolicy.keepFocused). Each result is a line of
// `results.txt`: `PASS name`, `FAIL name: why` or `NOTE text`; `DONE` ends it, and the app closes its main window.
import 'dart:async';
import 'dart:ffi';
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

// ignore_for_file: implementation_imports
import 'package:caney/caney.dart' show WindowFile;
import 'package:caney/notify.dart' show AppNotice, AppNotifier;
import 'package:caney/src/files/clipboard.dart';
import 'package:caney/src/files/desktop_hub.dart';
import 'package:caney/src/files/listen_io.dart';
import 'package:caney/src/files/win32_files.dart';
import 'package:caney/src/notify/win32_toasts.dart';
import 'package:caney/src/notify/windows_notifier.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'main.dart';

typedef _H = Pointer<Void>;

final _ole32 = DynamicLibrary.open('ole32.dll');
final _user32 = DynamicLibrary.open('user32.dll');
final _kernel32 = DynamicLibrary.open('kernel32.dll');
final _shell32 = DynamicLibrary.open('shell32.dll');
final _flutter = DynamicLibrary.open('flutter_windows.dll');

final _alloc = _ole32.lookupFunction<_H Function(IntPtr), _H Function(int)>(
  'CoTaskMemAlloc',
);
final _free = _ole32.lookupFunction<Void Function(_H), void Function(_H)>(
  'CoTaskMemFree',
);
final _createStream = _ole32
    .lookupFunction<
      Int32 Function(_H, Int32, Pointer<_H>),
      int Function(_H, int, Pointer<_H>)
    >('CreateStreamOnHGlobal');
final _marshal = _ole32
    .lookupFunction<
      Int32 Function(_H, Pointer<Uint8>, _H, Uint32, _H, Uint32),
      int Function(_H, Pointer<Uint8>, _H, int, _H, int)
    >('CoMarshalInterface');
final _releaseMarshalData = _ole32
    .lookupFunction<Int32 Function(_H), int Function(_H)>(
      'CoReleaseMarshalData',
    );
final _hglobalOfStream = _ole32
    .lookupFunction<
      Int32 Function(_H, Pointer<_H>),
      int Function(_H, Pointer<_H>)
    >('GetHGlobalFromStream');
final _globalAlloc = _kernel32
    .lookupFunction<_H Function(Uint32, IntPtr), _H Function(int, int)>(
      'GlobalAlloc',
    );
final _globalLock = _kernel32
    .lookupFunction<Pointer<Uint8> Function(_H), Pointer<Uint8> Function(_H)>(
      'GlobalLock',
    );
final _globalUnlock = _kernel32
    .lookupFunction<Int32 Function(_H), int Function(_H)>('GlobalUnlock');
final _globalSize = _kernel32
    .lookupFunction<IntPtr Function(_H), int Function(_H)>('GlobalSize');
final _findChild = _user32
    .lookupFunction<
      _H Function(_H, _H, Pointer<Uint16>, Pointer<Uint16>),
      _H Function(_H, _H, Pointer<Uint16>, Pointer<Uint16>)
    >('FindWindowExW');
final _getProp = _user32
    .lookupFunction<
      _H Function(_H, Pointer<Uint16>),
      _H Function(_H, Pointer<Uint16>)
    >('GetPropW');
final _clientToScreen = _user32
    .lookupFunction<
      Int32 Function(_H, Pointer<Int32>),
      int Function(_H, Pointer<Int32>)
    >('ClientToScreen');
final _postMessage = _user32
    .lookupFunction<
      Int32 Function(_H, Uint32, UintPtr, IntPtr),
      int Function(_H, int, int, int)
    >('PostMessageW');
final _getKeyboardState = _user32
    .lookupFunction<
      Int32 Function(Pointer<Uint8>),
      int Function(Pointer<Uint8>)
    >('GetKeyboardState');
final _setKeyboardState = _user32
    .lookupFunction<
      Int32 Function(Pointer<Uint8>),
      int Function(Pointer<Uint8>)
    >('SetKeyboardState');
final _mapKey = _user32
    .lookupFunction<Uint32 Function(Uint32, Uint32), int Function(int, int)>(
      'MapVirtualKeyW',
    );
final _foreground = _user32.lookupFunction<_H Function(), _H Function()>(
  'GetForegroundWindow',
);
final _openClipboard = _user32
    .lookupFunction<Int32 Function(_H), int Function(_H)>('OpenClipboard');
final _closeClipboard = _user32
    .lookupFunction<Int32 Function(), int Function()>('CloseClipboard');
final _emptyClipboard = _user32
    .lookupFunction<Int32 Function(), int Function()>('EmptyClipboard');
final _setClipboardData = _user32
    .lookupFunction<_H Function(Uint32, _H), _H Function(int, _H)>(
      'SetClipboardData',
    );
final _registerFormat = _user32
    .lookupFunction<
      Uint32 Function(Pointer<Uint16>),
      int Function(Pointer<Uint16>)
    >('RegisterClipboardFormatW');
final _parseName = _shell32
    .lookupFunction<
      Int32 Function(Pointer<Uint16>, _H, Pointer<_H>, Uint32, Pointer<Uint32>),
      int Function(Pointer<Uint16>, _H, Pointer<_H>, int, Pointer<Uint32>)
    >('SHParseDisplayName');
final _createDataObject = _shell32
    .lookupFunction<
      Int32 Function(_H, Uint32, Pointer<_H>, _H, Pointer<Uint8>, Pointer<_H>),
      int Function(_H, int, Pointer<_H>, _H, Pointer<Uint8>, Pointer<_H>)
    >('SHCreateDataObject');
final _ilClone = _shell32.lookupFunction<_H Function(_H), _H Function(_H)>(
  'ILClone',
);
final _ilRemoveLast = _shell32
    .lookupFunction<Int32 Function(_H), int Function(_H)>('ILRemoveLastID');
final _ilFindLast = _shell32.lookupFunction<_H Function(_H), _H Function(_H)>(
  'ILFindLastID',
);
final _ilFree = _shell32.lookupFunction<Void Function(_H), void Function(_H)>(
  'ILFree',
);
final _topLevel = _flutter
    .lookupFunction<_H Function(Int64, Int64), _H Function(int, int)>(
      'InternalFlutterWindows_WindowManager_GetTopLevelWindowHandle',
    );

final class _PointL extends Struct {
  @Int32()
  external int x;
  @Int32()
  external int y;
}

typedef _DragN = Int32 Function(_H, _H, Uint32, _PointL, Pointer<Uint32>);
typedef _DragD = int Function(_H, _H, int, _PointL, Pointer<Uint32>);
typedef _OverN = Int32 Function(_H, Uint32, _PointL, Pointer<Uint32>);
typedef _OverD = int Function(_H, int, _PointL, Pointer<Uint32>);

Pointer<T> _make<T extends NativeType>(int bytes) {
  final p = _alloc(bytes).cast<Uint8>();
  p.asTypedList(bytes).fillRange(0, bytes, 0);
  return p.cast();
}

Pointer<Uint16> _wide(String text) {
  final p = _make<Uint16>((text.length + 1) * 2);
  p.asTypedList(text.length).setAll(0, text.codeUnits);
  return p;
}

Pointer<Uint8> _iid(List<int> bytes) =>
    _make<Uint8>(16)..asTypedList(16).setAll(0, bytes);
const _iidDataObject = [
  0x0e,
  0x01,
  0,
  0,
  0,
  0,
  0,
  0,
  0xC0,
  0,
  0,
  0,
  0,
  0,
  0,
  0x46,
];
const _iidDropTarget = [
  0x22,
  0x01,
  0,
  0,
  0,
  0,
  0,
  0,
  0xC0,
  0,
  0,
  0,
  0,
  0,
  0,
  0x46,
];

late final File _results;
var _passed = 0;
var _failed = 0;

void _line(String text) =>
    _results.writeAsStringSync('$text\n', mode: FileMode.append, flush: true);

void _check(String name, bool ok, [String why = '']) {
  if (ok) {
    _passed++;
    _line('PASS $name');
  } else {
    _failed++;
    _line('FAIL $name: $why');
  }
}

Future<void> _frames([int count = 3]) async {
  for (var i = 0; i < count; i++) {
    await Future<void>.delayed(const Duration(milliseconds: 50));
    await WidgetsBinding.instance.endOfFrame;
  }
}

Future<bool> _until(
  bool Function() done, {
  Duration within = const Duration(seconds: 10),
}) async {
  final end = DateTime.now().add(within);
  while (!done()) {
    if (DateTime.now().isAfter(end)) return false;
    await Future<void>.delayed(const Duration(milliseconds: 50));
  }
  return true;
}

_H _topOf(int view) =>
    _topLevel(ui.PlatformDispatcher.instance.engineId!, view);

_H _viewWindowOf(int view) =>
    _findChild(_topOf(view), nullptr, _wide('FLUTTERVIEW'), nullptr);

/// The registered target of a view's window, or nullptr.
_H _targetOf(int view) =>
    _getProp(_topOf(view), _wide('OleDropTargetInterface'));

/// The physical screen point at the centre of [key]'s box, shifted by [dx] logical pixels.
({int x, int y}) _screenPoint(int view, GlobalKey key, {double dx = 0}) {
  final box = key.currentContext!.findRenderObject()! as RenderBox;
  final centre = box.localToGlobal(box.size.center(Offset(dx, 0)));
  final ratio = ui.PlatformDispatcher.instance.view(id: view)!.devicePixelRatio;
  final origin = _make<Int32>(8);
  _clientToScreen(_viewWindowOf(view), origin);
  final point = (
    x: origin[0] + (centre.dx * ratio).round(),
    y: origin[1] + (centre.dy * ratio).round(),
  );
  _free(origin.cast());
  return point;
}

/// An IDataObject of the shell for [paths], all in one folder.
_H _dataObjectOf(List<String> paths) {
  final absolute = <_H>[];
  for (final path in paths) {
    final out = _make<_H>(8);
    final result = _parseName(_wide(path), nullptr, out, 0, nullptr);
    if (result != 0) {
      throw StateError(
        'SHParseDisplayName of $path: 0x${(result & 0xFFFFFFFF).toRadixString(16)}',
      );
    }
    absolute.add(out.value);
  }
  final folder = _ilClone(absolute.first);
  _ilRemoveLast(folder);
  final children = _make<_H>(8 * paths.length);
  for (var i = 0; i < paths.length; i++) {
    children[i] = _ilFindLast(absolute[i]);
  }
  final out = _make<_H>(8);
  final result = _createDataObject(
    folder,
    paths.length,
    children,
    nullptr,
    _iid(_iidDataObject),
    out,
  );
  _ilFree(folder);
  absolute.forEach(_ilFree);
  if (result != 0) {
    throw StateError(
      'SHCreateDataObject: 0x${(result & 0xFFFFFFFF).toRadixString(16)}',
    );
  }
  return out.value;
}

void _releaseCom(_H object) {
  final release = object
      .cast<Pointer<Pointer<NativeFunction<Uint32 Function(_H)>>>>()
      .value[2]
      .asFunction<int Function(_H)>();
  release(object);
}

_PointL _pointL(({int x, int y}) at) => Struct.create<_PointL>()
  ..x = at.x
  ..y = at.y;

final _effect = _make<Uint32>(4);

/// Calls a target's DragEnter (3), DragOver (4), DragLeave (5) or Drop (6): the HRESULT and the effect.
({int result, int effect}) _call(
  _H target,
  int slot, {
  _H? data,
  ({int x, int y})? at,
  int allowed = 7,
}) {
  final vtable = target.cast<Pointer<_H>>().value;
  _effect.value = allowed;
  final int result;
  if (slot == 3 || slot == 6) {
    result = vtable[slot].cast<NativeFunction<_DragN>>().asFunction<_DragD>()(
      target,
      data!,
      1,
      _pointL(at!),
      _effect,
    );
  } else if (slot == 4) {
    result = vtable[slot].cast<NativeFunction<_OverN>>().asFunction<_OverD>()(
      target,
      1,
      _pointL(at!),
      _effect,
    );
  } else {
    result = vtable[slot]
        .cast<NativeFunction<Int32 Function(_H)>>()
        .asFunction<int Function(_H)>()(target);
  }
  return (result: result, effect: _effect.value);
}

List<String> _since(int mark) => heard.sublist(mark);

bool _overNow(int view, String area) {
  final prefix = 'view $view $area over ';
  final last = heard.lastWhere(
    (line) => line.startsWith(prefix),
    orElse: () => '${prefix}false',
  );
  return last.endsWith('true');
}

Future<void> _drops(int view, List<String> files, String tag) async {
  final panel = panels[view]!;
  final target = _targetOf(view);
  _check(
    '$tag: a drop target is registered on the window of view $view',
    target != nullptr,
  );
  if (target == nullptr) return;
  final data = _dataObjectOf(files);
  final names = files.map((path) => path.split('\\').last).join(', ');
  final inner = _screenPoint(view, panel.inner);
  final outer = _screenPoint(view, panel.outer, dx: 40);
  final hidden = _screenPoint(view, panel.hidden);
  final outside = _screenPoint(view, panel.inner, dx: -2000);

  var mark = heard.length;
  var got = _call(target, 3, data: data, at: inner);
  await _frames();
  _check(
    '$tag view $view: enter over the inner area copies',
    got.result == 0 && got.effect == 1,
    '$got',
  );
  _check(
    '$tag view $view: the inner area is told it is over',
    _overNow(view, 'inner') && !_overNow(view, 'outer'),
    '${_since(mark)}',
  );

  got = _call(target, 4, at: outer);
  await _frames();
  _check(
    '$tag view $view: over the outer area the outer is over and the inner not',
    got.effect == 1 && _overNow(view, 'outer') && !_overNow(view, 'inner'),
    '$got ${_since(mark)}',
  );

  got = _call(target, 4, at: outside);
  await _frames();
  _check(
    '$tag view $view: outside every area the effect is none and nothing is over',
    got.effect == 0 && !_overNow(view, 'outer') && !_overNow(view, 'inner'),
    '$got',
  );

  got = _call(target, 4, at: inner, allowed: 2);
  await _frames();
  _check(
    '$tag view $view: a source that only moves gets none',
    got.effect == 0 && !_overNow(view, 'inner'),
    '$got',
  );

  got = _call(target, 5);
  _check('$tag view $view: leave', got.result == 0);

  // The point decides: a drop on the inner area goes there alone, once, with every name.
  mark = heard.length;
  // The pastes before left the text there that the system's clipboard holds.
  panel.text.clear();
  _call(target, 3, data: data, at: inner);
  got = _call(target, 6, data: data, at: inner);
  await _frames();
  final dropped = _since(mark)
      .where((line) => line.contains('dropped'))
      .toList();
  _check(
    '$tag view $view: a drop on the inner area reaches it alone, once, with each name',
    got.effect == 1 &&
        dropped.length == 1 &&
        dropped.single == 'view $view inner dropped $names',
    '$got $dropped',
  );
  _check(
    '$tag view $view: after the drop nothing is over',
    !_overNow(view, 'inner') && !_overNow(view, 'outer'),
  );
  _check(
    '$tag view $view: the field shows nothing of it',
    panel.text.text.isEmpty,
  );

  mark = heard.length;
  _call(target, 3, data: data, at: hidden);
  got = _call(target, 6, data: data, at: hidden);
  await _frames();
  final underHidden = _since(mark)
      .where((line) => line.contains('dropped'))
      .toList();
  _check(
    '$tag view $view: a hidden area takes nothing: the outer one under it does',
    got.effect == 1 &&
        underHidden.length == 1 &&
        underHidden.single.startsWith('view $view outer dropped'),
    '$underHidden',
  );
  _releaseCom(data);
}

/// The clipboard's formats, held here when this process may not open the system's.
final class _HeldClipboard implements ClipboardCalls {
  Map<int, Uint8List> formats = {};

  @override
  final int pngFormat = _registerFormat(_wide('PNG'));

  @override
  bool open() => true;

  @override
  void close() {}

  @override
  void wait() {}

  @override
  bool available(int format) => formats.containsKey(format);

  @override
  bool textNotEmpty() =>
      (formats[13]?.length ?? 0) >= 2 &&
      (formats[13]![0] | formats[13]![1]) != 0;

  @override
  Uint8List? data(int format) =>
      formats[format] == null ? null : Uint8List.fromList(formats[format]!);

  @override
  String narrow(Uint8List bytes) => String.fromCharCodes(bytes);
}

_HeldClipboard? _held;

/// Answers the text field's own copy and paste, which ask the engine, from [_held].
final class _HeldMessenger implements BinaryMessenger {
  _HeldMessenger(this._engine);

  final BinaryMessenger _engine;

  @override
  Future<ByteData?>? send(String channel, ByteData? message) {
    const codec = JSONMethodCodec();
    if (channel != SystemChannels.platform.name || message == null) {
      return _engine.send(channel, message);
    }
    final call = codec.decodeMethodCall(message);
    if (!call.method.startsWith('Clipboard.')) {
      return _engine.send(channel, message);
    }
    final text = _held!.formats[13];
    return Future.value(
      codec.encodeSuccessEnvelope(switch (call.method) {
        'Clipboard.getData' when text != null => {
          'text': String.fromCharCodes(
            text.buffer.asUint16List(0, text.length ~/ 2 - 1),
          ),
        },
        'Clipboard.hasStrings' => {'value': text != null},
        _ => null,
      }),
    );
  }

  @override
  void setMessageHandler(String channel, MessageHandler? handler) =>
      _engine.setMessageHandler(channel, handler);

  @override
  Future<void> handlePlatformMessage(
    String channel,
    ByteData? data,
    ui.PlatformMessageResponseCallback? callback,
  ) async => ui.channelBuffers.push(channel, data, callback ?? (_) {});
}

final class _HeldBinding extends WidgetsFlutterBinding {
  @override
  BinaryMessenger createBinaryMessenger() =>
      _HeldMessenger(super.createBinaryMessenger());
}

void _lineOfMode() => _line('MODE ${_held == null ? 'system' : 'stand-in'}');

/// Chooses the clipboard, before there is a binding and before the app's areas ask for it: a stand-in, or the system's with CANEY_DESKTOP_PASTES=system.
void prepareChecks() {
  if (Platform.environment['CANEY_DESKTOP_PASTES'] == 'system') return;
  _held = _HeldClipboard();
  _HeldBinding();
  // This app is the test of the package's drops and pastes.
  // ignore: invalid_use_of_visible_for_testing_member
  desktopFilesForTesting = DesktopFiles(
    drops: Win32DropSystem(),
    clipboard: ClipboardFormats(_held!),
  );
}

// The clipboard, set to [formats] (format -> bytes, each in its own global memory).
Future<void> _setClipboard(Map<int, Uint8List> formats) async {
  final held = _held;
  if (held != null) {
    held.formats = formats;
    return;
  }
  for (var attempt = 0; _openClipboard(nullptr) == 0; attempt++) {
    // Pasting now would paste what is the person's.
    if (attempt == 50) throw StateError('another program holds the clipboard');
    await Future<void>.delayed(const Duration(milliseconds: 20));
  }
  _emptyClipboard();
  for (final MapEntry(key: format, value: bytes) in formats.entries) {
    final memory = _globalAlloc(0x0002, bytes.length);
    _globalLock(memory).asTypedList(bytes.length).setAll(0, bytes);
    _globalUnlock(memory);
    _setClipboardData(format, memory);
  }
  _closeClipboard();
}

// A CF_HDROP block of wide names: each path ends with a zero of its own, and one more ends the list.
Uint8List _hdrop(List<String> paths) {
  final list = <int>[];
  for (final path in paths) {
    list
      ..addAll(path.codeUnits)
      ..add(0);
  }
  list.add(0);
  final block = ByteData(20 + list.length * 2)
    ..setUint32(0, 20, Endian.little)
    ..setUint32(16, 1, Endian.little);
  for (var i = 0; i < list.length; i++) {
    block.setUint16(20 + i * 2, list[i], Endian.little);
  }
  return block.buffer.asUint8List();
}

Uint8List _text(String text) {
  final bytes = ByteData((text.length + 1) * 2);
  for (var i = 0; i < text.length; i++) {
    bytes.setUint16(i * 2, text.codeUnitAt(i), Endian.little);
  }
  return bytes.buffer.asUint8List();
}

// A 2 by 2 bitmap, 24 bits, bottom-up: red and green below, blue and white above.
Uint8List _dib() {
  final bytes = ByteData(40 + 16)
    ..setUint32(0, 40, Endian.little)
    ..setInt32(4, 2, Endian.little)
    ..setInt32(8, 2, Endian.little)
    ..setUint16(12, 1, Endian.little)
    ..setUint16(14, 24, Endian.little);
  final rows = [0, 0, 255, 0, 255, 0, 0, 0, 255, 0, 0, 255, 255, 255, 0, 0];
  for (var i = 0; i < rows.length; i++) {
    bytes.setUint8(40 + i, rows[i]);
  }
  return bytes.buffer.asUint8List();
}

Future<Uint8List> _png() async {
  final recorder = ui.PictureRecorder();
  ui.Canvas(recorder).drawRect(
    const Rect.fromLTWH(0, 0, 3, 3),
    ui.Paint()..color = const Color(0xFF00FF00),
  );
  final image = await recorder.endRecording().toImage(3, 3);
  final data = await image.toByteData(format: ui.ImageByteFormat.png);
  image.dispose();
  return data!.buffer.asUint8List();
}

const _vkShift = 0x10, _vkControl = 0x11, _vkInsert = 0x2D, _vkV = 0x56;

Future<void> _press(int view, {bool shiftInsert = false}) async {
  final window = _viewWindowOf(view);
  final modifier = shiftInsert ? _vkShift : _vkControl;
  final key = shiftInsert ? _vkInsert : _vkV;
  final state = _make<Uint8>(256);
  int lParam(int vk, bool up) =>
      1 |
      (_mapKey(vk, 0) << 16) |
      (vk == _vkInsert ? 1 << 24 : 0) |
      (up ? 0xC0000000 : 0);
  _getKeyboardState(state);
  state[modifier] = 0x80;
  state[modifier == _vkShift ? 0xA0 : 0xA2] = 0x80;
  _setKeyboardState(state);
  _postMessage(window, 0x0100, modifier, lParam(modifier, false));
  _postMessage(window, 0x0100, key, lParam(key, false));
  _postMessage(window, 0x0101, key, lParam(key, true));
  await Future<void>.delayed(const Duration(milliseconds: 200));
  state[modifier] = 0;
  state[modifier == _vkShift ? 0xA0 : 0xA2] = 0;
  _setKeyboardState(state);
  _postMessage(window, 0x0101, modifier, lParam(modifier, true));
  await Future<void>.delayed(const Duration(milliseconds: 300));
  await _frames();
}

Future<void> _pastes(int view, List<String> files, String folder) async {
  final panel = panels[view]!;
  panel.field.requestFocus();
  await _frames();
  _check('view $view: the field has the focus', panel.field.hasFocus);
  final pngFormat = _registerFormat(_wide('PNG'));
  final png = await _png();

  // What the areas were given, whether the key went on toward the field, and the field's text.
  Future<(List<String>, bool, String)> pasteOf(
    Map<int, Uint8List> formats, {
    bool shiftInsert = false,
  }) async {
    panel.text.clear();
    final mark = heard.length;
    await _setClipboard(formats);
    await _press(view, shiftInsert: shiftInsert);
    final lines = _since(mark);
    return (
      lines.where((line) => line.contains('pasted')).toList(),
      lines.contains('view $view paste key went on'),
      panel.text.text,
    );
  }

  // Not what they are.
  String said(List<String> lines, bool wentOn, String text) =>
      '${lines.length} given to the area, the key ${wentOn ? 'went on' : 'did not go on'}, ${text.length} letters in the field';

  var (lines, wentOn, text) = await pasteOf({15: _hdrop(files)});
  final names = files
      .map((path) => path.split('\\').last)
      .map((name) => '$name null true')
      .join(', ');
  _check(
    'view $view: Ctrl+V of files gives them to the area, the field gets nothing',
    lines.length == 1 &&
        lines.single == 'view $view pasted $names' &&
        !wentOn &&
        text.isEmpty,
    said(lines, wentOn, text),
  );
  final paths = pasted.last.map((file) => file.path).toList();
  _check(
    'view $view: the pasted files have their paths and sizes',
    paths.join('|') == files.join('|') &&
        pasted.last.every((file) => file.size != null),
    '${paths.length} files',
  );

  (lines, wentOn, text) = await pasteOf({15: _hdrop(files)}, shiftInsert: true);
  _check(
    'view $view: Shift+Insert of files does the same',
    lines.length == 1 && !wentOn && text.isEmpty,
    said(lines, wentOn, text),
  );

  (lines, wentOn, text) = await pasteOf({pngFormat: png});
  final pngBytes = await pasted.last.single.readAsBytes();
  _check(
    'view $view: Ctrl+V of a PNG gives image.png, its bytes as they were',
    lines.length == 1 &&
        lines.single == 'view $view pasted image.png image/png false' &&
        !wentOn &&
        _same(pngBytes, png),
    said(lines, wentOn, text),
  );

  (lines, wentOn, text) = await pasteOf({8: _dib()});
  var decoded = '';
  if (lines.length == 1) {
    final bytes = await pasted.last.single.readAsBytes();
    final codec = await ui.instantiateImageCodec(bytes);
    final frame = await codec.getNextFrame();
    final pixels = (await frame.image.toByteData())!.buffer.asUint8List();
    decoded =
        '${frame.image.width}x${frame.image.height} ${pixels.sublist(0, 4)} ${pixels.sublist(12, 16)}';
    frame.image.dispose();
    codec.dispose();
  }
  _check(
    'view $view: Ctrl+V of a DIB gives a PNG of it, top row first',
    lines.length == 1 &&
        !wentOn &&
        decoded == '2x2 [0, 0, 255, 255] [0, 255, 0, 255]',
    said(lines, wentOn, text),
  );

  (lines, wentOn, text) = await pasteOf({13: _text('plain words')});
  _check(
    'view $view: Ctrl+V of text alone goes on to the field, no area gets anything',
    lines.isEmpty && wentOn && text == 'plain words',
    said(lines, wentOn, text),
  );

  (lines, wentOn, text) = await pasteOf({13: _text('cells'), 8: _dib()});
  _check(
    'view $view: Ctrl+V of text and a picture goes on to the field, gives no picture',
    lines.isEmpty && wentOn && text == 'cells',
    said(lines, wentOn, text),
  );

  // A paste button: clipboardFiles from the panel's click, with the focus outside every FilePasteArea.
  Future<List<WindowFile>> button(Map<int, Uint8List> formats) async {
    await _setClipboard(formats);
    FocusManager.instance.primaryFocus?.unfocus();
    await _frames();
    return panel.readClipboard!();
  }

  var read = await button({15: _hdrop(files)});
  _check(
    'view $view: clipboardFiles with the focus on no area gives the files, with their paths',
    read.map((file) => file.path).join('|') == files.join('|') &&
        !panel.field.hasFocus,
    '${read.length} files',
  );
  read = await button({pngFormat: png});
  _check(
    'view $view: clipboardFiles of a PNG gives image.png, its bytes as they were',
    read.length == 1 &&
        read.single.name == 'image.png' &&
        _same(await read.single.readAsBytes(), png),
    '${read.length} files',
  );
  read = await button({13: _text('plain words')});
  _check(
    'view $view: clipboardFiles of text alone gives nothing',
    read.isEmpty,
    '${read.length} files',
  );
}

bool _same(Uint8List a, Uint8List b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

// The target of [view] marshalled for another process, kept until [_unmarshal].
final _marshalled = <_H>[];

void _marshalTarget(int view, File out) {
  final stream = _make<_H>(8);
  _createStream(nullptr, 1, stream);
  final result = _marshal(
    stream.value,
    _iid(_iidDropTarget),
    _targetOf(view),
    0,
    nullptr,
    1,
  );
  final memory = _make<_H>(8);
  _hglobalOfStream(stream.value, memory);
  final bytes = _globalLock(memory.value)
      .asTypedList(_globalSize(memory.value));
  out.writeAsBytesSync(bytes);
  _globalUnlock(memory.value);
  _marshalled.add(stream.value);
  _check(
    'view $view: the target is marshalled for another process',
    result == 0,
    '0x${(result & 0xFFFFFFFF).toRadixString(16)}',
  );
}

void _unmarshal() {
  int seek(_H stream) => stream
      .cast<
        Pointer<Pointer<NativeFunction<Int32 Function(_H, Int64, Uint32, _H)>>>
      >()
      .value[5]
      .asFunction<int Function(_H, int, int, _H)>()(stream, 0, 0, nullptr);
  for (final stream in _marshalled) {
    seek(stream);
    _releaseMarshalData(stream);
    _releaseCom(stream);
  }
  _marshalled.clear();
}

Future<void> _fromAnotherProcess(
  Directory folder,
  List<int> views,
  List<String> files,
) async {
  final points = StringBuffer();
  for (final view in views) {
    _marshalTarget(view, File('${folder.path}\\target-$view.bin'));
    final inner = _screenPoint(view, panels[view]!.inner);
    final outer = _screenPoint(view, panels[view]!.outer, dx: 40);
    points.writeln('$view ${inner.x} ${inner.y} ${outer.x} ${outer.y}');
  }
  File('${folder.path}\\files.txt').writeAsStringSync(files.join('\n'));
  final mark = heard.length;
  File('${folder.path}\\points.txt').writeAsStringSync(points.toString());
  final done = File('${folder.path}\\remote-done.txt');
  final answered = await _until(
    done.existsSync,
    within: const Duration(seconds: 60),
  );
  await _frames();
  _check('another process called both windows\' targets', answered);
  if (answered) {
    _line('NOTE from the other process: ${done.readAsStringSync().trim()}');
  }
  final names = files.map((path) => path.split('\\').last).join(', ');
  for (final view in views) {
    final lines = _since(mark)
        .where(
          (line) => line.startsWith('view $view ') && line.contains('dropped'),
        )
        .toList();
    _check(
      'from another process, view $view: its inner area took the drop alone, once',
      lines.length == 1 && lines.single == 'view $view inner dropped $names',
      '$lines',
    );
    // The calls come with no frame between them, so what the areas drew is not each step: the target's answers are.
    _check(
      'from another process, view $view: copy answered to enter, over each area and the drop',
      answered &&
          done.readAsStringSync().contains(
            'view $view: enter 0/1 over-outer 0/1 over-inner 0/1 drop 0/1',
          ),
    );
  }
  _unmarshal();
}

// A folder dropped is given with its path and no size, and only its bytes cannot be read.
Future<void> _folderDrop(int view, String parent) async {
  final made = Directory('$parent\\a folder')..createSync();
  // The shell gives long names; TEMP may be in short ones (`LONGNA~1`).
  final inside = Directory(made.resolveSymbolicLinksSync());
  final target = _targetOf(view);
  final data = _dataObjectOf([inside.path]);
  final at = _screenPoint(view, panels[view]!.inner);
  final count = dropped.length;
  _call(target, 3, data: data, at: at);
  final got = _call(target, 6, data: data, at: at);
  _releaseCom(data);
  await _frames();
  final given = dropped.length == count + 1
      ? dropped.last
      : const <WindowFile>[];
  var read = 'not read';
  if (given.length == 1) {
    try {
      await given.single.readAsBytes();
      read = 'read';
    } on FileSystemException {
      read = 'FileSystemException';
    }
  }
  _check(
    'view $view: a folder dropped is given with its path, no size, and bytes that cannot be read',
    got.effect == 1 &&
        given.length == 1 &&
        given.single.path == inside.path &&
        given.single.size == null &&
        read == 'FileSystemException',
    '$got ${given.map((file) => '${file.path} ${file.size}')} $read',
  );
}

// A drop on [view]'s inner area whose onFiles runs [inside] last, in the drop's call.
Future<({int result, int effect})> _dropWhile(
  int view,
  String path,
  void Function() inside,
) async {
  final target = _targetOf(view);
  final data = _dataObjectOf([path]);
  final at = _screenPoint(view, panels[view]!.inner);
  onDropped = (dropped) {
    if (dropped == view) inside();
  };
  try {
    _call(target, 3, data: data, at: at);
    return _call(target, 6, data: data, at: at);
  } finally {
    onDropped = null;
    _releaseCom(data);
  }
}

void _noteForeground(String when, List<int> views) {
  final front = _foreground();
  final ours = views.any((view) => _topOf(view) == front);
  _line(
    'NOTE $when, the window in front is ${ours ? 'one of the app\'s' : 'another program\'s'}',
  );
}

/// Runs the checks and closes the app.
Future<void> runChecks(String folderPath) async {
  final folder = Directory(folderPath)..createSync(recursive: true);
  _results = File('${folder.path}\\results.txt')..writeAsStringSync('');
  WidgetsBinding.instance.focusManager.lifecyclePolicy = .keepFocused;
  try {
    _lineOfMode();
    await _until(() => panels.isNotEmpty);
    await _frames(5);
    final files = Directory('${folder.path}\\files')..createSync();
    final paths = <String>[];
    for (final name in ['a.txt', 'Ñandú 日本 ✓.txt', 'b c.pdf']) {
      final file = File('${files.path}\\$name')
        ..writeAsStringSync('caney $name');
      paths.add(file.path);
    }
    final first = panels.keys.single;
    final handle = panels[first]!.openWindow!();
    _check('a second window opens', handle != null);
    await _until(() => panels.length == 2);
    await _frames(10);
    final second = panels.keys.firstWhere((view) => view != first);
    _check(
      'the two windows are two top-level windows',
      _topOf(first) != _topOf(second) && _topOf(second) != nullptr,
    );

    await _drops(first, paths, 'in process');
    await _drops(second, paths, 'in process');
    await _fromAnotherProcess(folder, [first, second], paths);
    await _folderDrop(first, files.path);
    _noteForeground('after the drops', [first, second]);
    await _pastes(first, paths, folder.path);
    await _pastes(second, paths, folder.path);

    _noteForeground('after the pastes', [first, second]);
    final secondTop = _topOf(second);
    // The app's onFiles closes the window the drop is on: its target is revoked and let go while OLE's Drop is still under way.
    var revokedInside = false;
    var got = await _dropWhile(second, paths.first, () {
      handle!.close();
      revokedInside =
          _getProp(secondTop, _wide('OleDropTargetInterface')) == nullptr;
    });
    _line(
      'NOTE onFiles closed its window: the target was ${revokedInside ? 'revoked before Drop returned' : 'still there when Drop returned'}',
    );
    _check(
      'a drop whose onFiles closes its window answers copy',
      got.result == 0 && got.effect == 1,
      '$got',
    );
    await _until(() => panels.length == 1);
    await _frames(5);
    _check(
      'the closed window\'s target is gone with it',
      _getProp(secondTop, _wide('OleDropTargetInterface')) == nullptr,
    );
    // The app's onFiles takes away every area of the first window: its target goes with the frame after.
    got = await _dropWhile(
      first,
      paths.first,
      () => withoutAreas.value = {first},
    );
    await _frames(5);
    _check(
      'a drop whose onFiles takes the window\'s areas away answers copy, and the target goes after',
      got.result == 0 && got.effect == 1 && _targetOf(first) == nullptr,
      '$got',
    );
    withoutAreas.value = const {};
    await _frames(5);
    await _drops(first, paths, 'after the second window closed');
  } catch (error, stack) {
    _check('the checks ran to the end', false, '$error\n$stack');
  }
  _line('DONE $_passed passed, $_failed failed');
  // The main window closes as a person would close it: the runner ends the app.
  _postMessage(_topOf(panels.keys.first), 0x0010, 0, 0);
}

/// One start of the app under `restart.ps1`: opens the second window, then says it is ready (`starts.txt`) for the script to restart
/// it; at the start after the last restart, drops files on each window's registered target and writes `results.txt`.
Future<void> runRestartCheck(String folderPath) async {
  final folder = Directory(folderPath)..createSync(recursive: true);
  final starts = File('${folder.path}\\starts.txt');
  final start = starts.existsSync() ? starts.readAsLinesSync().length + 1 : 1;
  final restarts =
      int.tryParse(Platform.environment['CANEY_DESKTOP_RESTARTS'] ?? '') ?? 3;
  _results = File('${folder.path}\\results.txt');
  try {
    await _until(() => panels.isNotEmpty);
    await _frames(5);
    final first = panels.keys.first;
    final handle = panels[first]!.openWindow!();
    await _until(() => panels.length == 2);
    await _frames(10);
    // Each start shows a notice and leaves it shown across the restart, with its toast's address for the last start to click.
    final notifyId =
        Platform.environment['CANEY_DESKTOP_NOTIFY_ID'] ??
        'caney.test.desktop-restart';
    final notifier = WindowsNotifier(
      Win32Toasts.instance,
      appName: 'caney test',
      appId: notifyId,
    );
    final toasts = File('${folder.path}\\toasts.txt');
    if (start <= restarts) {
      if (await notifier.show(
        AppNotice(
          id: 'restart',
          title: 'caney test',
          body: 'start $start',
          silent: true,
        ),
      )) {
        // ignore: invalid_use_of_visible_for_testing_member
        for (final toast in Win32Toasts.instance.shownToasts) {
          toasts.writeAsStringSync(
            '$toast\n',
            mode: FileMode.append,
            flush: true,
          );
        }
      }
      starts.writeAsStringSync(
        'ready $start $pid ${panels.length}\n',
        mode: FileMode.append,
        flush: true,
      );
      return;
    }
    _results.writeAsStringSync('');
    _line('NOTE start $start, after $restarts restarts');
    _lineOfMode();
    _check('the second window opens again', handle != null);
    final dir = Directory('${folder.path}\\files')..createSync();
    final file = File('${dir.path}\\r.txt')..writeAsStringSync('caney');
    for (final view in panels.keys.toList()) {
      final target = _targetOf(view);
      _check(
        'view $view: a drop target is registered where areas are drawn, none elsewhere',
        drawAreas == (target != nullptr),
      );
      if (target == nullptr) continue;
      final data = _dataObjectOf([file.path]);
      final inner = _screenPoint(view, panels[view]!.inner);
      final mark = heard.length;
      final entered = _call(target, 3, data: data, at: inner);
      final dropped = _call(target, 6, data: data, at: inner);
      await _frames();
      final lines = _since(mark)
          .where((line) => line.contains('dropped'))
          .toList();
      _check(
        'view $view: a drop through the registered target reaches the inner area once',
        entered.effect == 1 &&
            dropped.effect == 1 &&
            lines.length == 1 &&
            lines.single == 'view $view inner dropped r.txt',
        '$entered $dropped $lines',
      );
      _releaseCom(data);
    }
    // A paste keeps nothing with Windows between two isolates: the keys and the clipboard are read anew.
    if (drawAreas) {
      for (final view in panels.keys.toList()) {
        await _pastes(view, [file.path], folder.path);
      }
    }
    await _restartNotices(notifier, notifyId, toasts);
  } catch (error, stack) {
    _check('the restart check ran to the end', false, '$error\n$stack');
  }
  _line('DONE $_passed passed, $_failed failed');
  _postMessage(_topOf(panels.keys.first), 0x0010, 0, 0);
}

// After the restarts: the toast an earlier isolate left is clicked as Windows would click it, and meets this isolate's code, which
// gives no id for it; then a notice replaces it, is withdrawn, and what showing left is taken away.
Future<void> _restartNotices(
  WindowsNotifier notifier,
  String appId,
  File toasts,
) async {
  final system = Win32Toasts.instance;
  List<String> history() => [
    for (final toast in system.history(appId)) '${toast.group}/${toast.tag}',
  ];
  _check(
    'the notice an earlier isolate showed is still shown',
    history().toString() == '[caney/restart]',
    '${history()}',
  );
  final opened = <String>[];
  final listening = notifier.opened.listen(opened.add);
  final earlier = [
    if (toasts.existsSync())
      for (final line in toasts.readAsLinesSync()) ?int.tryParse(line),
  ];
  // ignore: invalid_use_of_visible_for_testing_member
  final answered = await system.activateFromMta(earlier);
  await _frames();
  _check(
    'clicks on the toasts of earlier isolates reach this one\'s code and give no id',
    earlier.isNotEmpty && answered == earlier.length && opened.isEmpty,
    '${earlier.length} toasts, $answered answered, opened $opened',
  );
  _check(
    'a notice replaces the earlier one after the restarts',
    await notifier.show(
          const AppNotice(id: 'restart', title: 'caney test', silent: true),
        ) &&
        history().toString() == '[caney/restart]',
    '${history()} ${notifier.lastProblem}',
  );
  notifier.withdraw('restart');
  _check('it is withdrawn', history().isEmpty, '${history()}');
  await listening.cancel();
  notifier.dispose();
  AppNotifier.forget(appName: 'caney test', appId: appId);
}
