// The checks the app runs on itself on macOS when CANEY_DESKTOP_CHECK names a folder (`tool/desktop_test/check_macos.sh` runs it),
// with no mouse and no keyboard of the person's:
//
// - drops: the runner's driver (`macos/Runner/CheckDriver.swift`) calls caney's drop view in each window as AppKit calls a drag
//   destination, with a stand-in NSDraggingInfo over a pasteboard holding real files; the view asks this isolate synchronously;
// - pastes: the driver fills a pasteboard of its own, which caney reads in place of the general one (so the person's is left
//   alone), and posts Cmd+V to the view's window as key events;
// - drag sessions: AppKit runs a real one from a window of the driver's to a point of the view, and finds the destination itself;
// - notices: caney's plug-in shows them through a centre of the driver's (`CentreStandIn.swift`), which asks the person nothing
//   and calls caney's delegate as the real centre does, from a thread of its own: presenting, clicks and dismissals.
//
// Each result is a line of `results.txt`: `PASS name`, `FAIL name: why` or `NOTE text`; `DONE` ends it, and the app closes its main
// window, which ends it.
import 'dart:async';
import 'dart:io';

// ignore_for_file: implementation_imports
import 'package:caney/caney.dart' show AppWindows, WindowFile;
import 'package:caney/notify.dart';
import 'package:caney/src/files/listen_io.dart';
import 'package:caney/src/files/macos_plugin.dart';
import 'package:caney/src/notify/macos_notices.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'main.dart';

const _drive = MethodChannel('caney_check/drive');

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

/// Frames waited for that did not come within 5 seconds: a check goes on and says so at the end, rather than waiting forever.
var _framesMissed = 0;

Future<void> _frames([int count = 3]) async {
  for (var i = 0; i < count; i++) {
    await Future<void>.delayed(const Duration(milliseconds: 50));
    await WidgetsBinding.instance.endOfFrame.timeout(
      const Duration(seconds: 5),
      onTimeout: () => _framesMissed++,
    );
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

/// Reads the driver's pasteboard (`CheckDriver.pasteboard`, named by the process) in place of the general one, before the app's
/// areas ask for the files. The plug-in is asked over a channel at once, so the binding is made first.
void prepareMacChecks() {
  WidgetsFlutterBinding.ensureInitialized();
  // This app is the test of the package's drops and pastes.
  // ignore: invalid_use_of_visible_for_testing_member
  desktopFilesForTesting = macDesktopFiles(
    MacPluginCalls(pasteboard: 'caney.check.$pid'),
  );
}

/// The centre of [key]'s box in its view, logical pixels from the top left, shifted by [dx].
List<double> _point(GlobalKey key, {double dx = 0}) {
  final box = key.currentContext!.findRenderObject()! as RenderBox;
  final centre = box.localToGlobal(box.size.center(Offset(dx, 0)));
  return [centre.dx, centre.dy];
}

/// One drag: each step `[kind, point, operations]` (kind 0 enter, 1 over, 2 exit, 3 drop; operations 1 copy, 2 move only).
Future<List<int>> _drag(
  int view,
  List<(int, List<double>, int)> steps, {
  List<String> paths = const [],
  bool promised = false,
}) async {
  final answers = await _drive.invokeListMethod<int>('drag', {
    'view': view,
    'paths': paths,
    'promised': promised,
    'steps': [
      for (final (kind, at, operations) in steps)
        [kind.toDouble(), at[0], at[1], operations.toDouble()],
    ],
  });
  return answers!;
}

const _copy = 1, _none = 0;

List<String> _since(int mark) => heard.sublist(mark);

/// [path] as macOS gives it back: its file URLs name a file in decomposed form, so the `Ñandú` written here comes back as `N` and a
/// combining tilde, `u` and a combining acute. Only the characters of these checks' names are mapped.
String _asGiven(String path) =>
    path.replaceAll('Ñ', 'N\u0303').replaceAll('ú', 'u\u0301');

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
  final has = await _drive.invokeMethod<bool>('hasDropView', {'view': view});
  _check('$tag: caney\'s drop view is over view $view', has == true);
  if (has != true) return;
  final names = files.map((path) => _asGiven(path).split('/').last).join(', ');
  final inner = _point(panel.inner);
  final outer = _point(panel.outer, dx: 40);
  final hidden = _point(panel.hidden);
  final outside = _point(panel.inner, dx: -2000);

  var mark = heard.length;
  var got = await _drag(view, [(0, inner, 1)], paths: files);
  await _frames();
  _check(
    '$tag view $view: enter over the inner area copies, and it is told',
    got.single == _copy && _overNow(view, 'inner') && !_overNow(view, 'outer'),
    '$got ${_since(mark)}',
  );
  got = await _drag(view, [(1, outer, 1)], paths: files);
  await _frames();
  _check(
    '$tag view $view: over the outer area the outer is over and the inner not',
    got.single == _copy && _overNow(view, 'outer') && !_overNow(view, 'inner'),
    '$got ${_since(mark)}',
  );
  got = await _drag(view, [(1, outside, 1)], paths: files);
  await _frames();
  _check(
    '$tag view $view: outside every area none, and nothing is over',
    got.single == _none && !_overNow(view, 'outer') && !_overNow(view, 'inner'),
    '$got',
  );
  got = await _drag(view, [(1, inner, 2)], paths: files);
  await _frames();
  _check(
    '$tag view $view: a source that only moves gets none',
    got.single == _none && !_overNow(view, 'inner'),
    '$got',
  );
  await _drag(view, [(2, inner, 1)], paths: files);

  mark = heard.length;
  got = await _drag(view, [(0, inner, 1), (3, inner, 1)], paths: files);
  await _frames();
  final dropped = _since(mark)
      .where((line) => line.contains('dropped'))
      .toList();
  _check(
    '$tag view $view: a drop on the inner area reaches it alone, once, with each name',
    got[1] == 1 &&
        dropped.length == 1 &&
        dropped.single == 'view $view inner dropped $names',
    '$got $dropped',
  );
  _check(
    '$tag view $view: after the drop nothing is over, and the field shows nothing',
    !_overNow(view, 'inner') &&
        !_overNow(view, 'outer') &&
        panel.text.text.isEmpty,
  );

  mark = heard.length;
  got = await _drag(view, [(0, hidden, 1), (3, hidden, 1)], paths: files);
  await _frames();
  final underHidden = _since(mark)
      .where((line) => line.contains('dropped'))
      .toList();
  _check(
    '$tag view $view: a hidden area takes nothing: the outer one under it does',
    got[1] == 1 &&
        underHidden.length == 1 &&
        underHidden.single.startsWith('view $view outer dropped'),
    '$underHidden',
  );

  mark = heard.length;
  got = await _drag(view, [(0, inner, 1), (3, inner, 1)], promised: true);
  await _frames();
  _check(
    '$tag view $view: files only promised get none, and nobody is given anything',
    got[0] == _none &&
        got[1] == 0 &&
        _since(mark).every((line) => !line.contains('dropped')),
    '$got ${_since(mark)}',
  );
}

/// Drag sessions AppKit runs itself (`CheckDriver.sessionDrag`): AppKit's own search finds caney's drop view and calls it, and
/// the files come from the session's pasteboard.
Future<void> _sessionDrops(int view, List<String> files) async {
  final names = files.map((path) => _asGiven(path).split('/').last).join(', ');
  final inner = _point(panels[view]!.inner);
  var mark = heard.length;
  var got = await _drive.invokeMethod<int>('sessionDrag', {
    'view': view,
    'x': inner[0],
    'y': inner[1],
    'paths': files,
  });
  await _frames();
  var lines = _since(mark);
  final dropped = lines.where((line) => line.contains('dropped')).toList();
  _check(
    'view $view: a drag session AppKit runs onto the inner area: it is given the files once, nothing is over after, and the source sees a copy',
    got == 1 &&
        dropped.length == 1 &&
        dropped.single == 'view $view inner dropped $names' &&
        !_overNow(view, 'inner'),
    '$got $lines',
  );
  // While AppKit runs the session the main run loop's timers barely fire (once in a second, measured in a plain AppKit
  // program), so whether a frame shows the area as over before the drop is told, not checked.
  _line(
    'NOTE view $view: during the session the inner area was '
    '${lines.contains('view $view inner over true') ? '' : 'not '}built as over',
  );
  // Inside the view, in the panel's margin, outside every area.
  mark = heard.length;
  got = await _drive.invokeMethod<int>('sessionDrag', {
    'view': view,
    'x': 8.0,
    'y': 8.0,
    'paths': files,
  });
  await _frames();
  lines = _since(mark);
  _check(
    'view $view: a drag session that ends outside every area ends with none, and nobody is given anything',
    got == 0 && lines.every((line) => !line.contains('dropped')),
    '$got $lines',
  );
}

Future<void> _droppedFiles(int view, List<String> files) async {
  final count = dropped.length;
  await _drag(view, [
    (0, _point(panels[view]!.inner), 1),
    (3, _point(panels[view]!.inner), 1),
  ], paths: files);
  await _frames();
  final given = dropped.length == count + 1
      ? dropped.last
      : const <WindowFile>[];
  final sizes = [for (final path in files) File(path).lengthSync()];
  _check(
    'view $view: the files dropped have their paths and sizes',
    given.map((file) => file.path).join('|') == files.map(_asGiven).join('|') &&
        given.map((file) => file.size).join('|') == sizes.join('|'),
    '${given.map((file) => '${file.path} ${file.size}')}',
  );
}

Future<void> _folderDrop(int view, String parent) async {
  final inside = Directory('$parent/a folder')..createSync();
  final count = dropped.length;
  final at = _point(panels[view]!.inner);
  final got = await _drag(view, [(0, at, 1), (3, at, 1)], paths: [inside.path]);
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
    got[1] == 1 &&
        given.length == 1 &&
        given.single.path == inside.path &&
        given.single.size == null &&
        read == 'FileSystemException',
    '$got ${given.map((file) => '${file.path} ${file.size}')} $read',
  );
}

/// A PNG of 3 by 3 green pixels, made here and not by the engine: under a Metal stand-in the engine draws nothing, so a picture it
/// renders or decodes reads back empty.
Uint8List _png() {
  List<int> chunk(String type, List<int> data) {
    final body = [...type.codeUnits, ...data];
    return [..._bigEndian(data.length), ...body, ..._bigEndian(_crc(body))];
  }

  final rows = [
    for (var y = 0; y < 3; y++) ...[
      0,
      for (var x = 0; x < 3; x++) ...[0, 255, 0, 255],
    ],
  ];
  return Uint8List.fromList([
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, //
    ...chunk('IHDR', [..._bigEndian(3), ..._bigEndian(3), 8, 6, 0, 0, 0]),
    ...chunk('IDAT', ZLibCodec().encode(rows)),
    ...chunk('IEND', const []),
  ]);
}

List<int> _bigEndian(int value) => [
  (value >> 24) & 0xFF,
  (value >> 16) & 0xFF,
  (value >> 8) & 0xFF,
  value & 0xFF,
];

int _crc(List<int> bytes) {
  var crc = 0xFFFFFFFF;
  for (final byte in bytes) {
    crc ^= byte;
    for (var bit = 0; bit < 8; bit++) {
      crc = crc & 1 != 0 ? 0xEDB88320 ^ (crc >> 1) : crc >> 1;
    }
  }
  return crc ^ 0xFFFFFFFF;
}

/// The size of an 8-bit RGB or RGBA [png] and whether its first pixel is green, give or take a colour profile, read without the
/// engine. The first pixel of the first row is stored as it is whatever the row's filter.
String _sizeAndGreen(Uint8List png) {
  final data = ByteData.sublistView(png);
  var at = 8;
  var width = 0, height = 0, channels = 0;
  final compressed = <int>[];
  while (at + 8 <= png.length) {
    final length = data.getUint32(at);
    final type = String.fromCharCodes(png.sublist(at + 4, at + 8));
    final body = png.sublist(at + 8, at + 8 + length);
    if (type == 'IHDR') {
      width = data.getUint32(at + 8);
      height = data.getUint32(at + 12);
      if (body[8] != 8) return '${width}x$height depth ${body[8]}';
      channels = switch (body[9]) {
        2 => 3,
        6 => 4,
        _ => 0,
      };
    } else if (type == 'IDAT') {
      compressed.addAll(body);
    }
    at += 12 + length;
  }
  if (channels == 0) return '${width}x$height not RGB';
  final rows = ZLibCodec().decode(compressed);
  final alpha = channels == 4 ? rows[4] : 255;
  final green = rows[1] < 60 && rows[2] > 200 && rows[3] < 60 && alpha == 255;
  return '${width}x$height $green';
}

bool _same(Uint8List a, Uint8List b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

Future<void> _pastes(int view, List<String> files) async {
  final panel = panels[view]!;
  panel.field.requestFocus();
  await _frames();
  _check('view $view: the field has the focus', panel.field.hasFocus);
  final png = _png();

  // What the area was given, whether the key went on toward the field, and the field's text. The field reads the general
  // pasteboard through the engine, so its text is not checked: the key going on is.
  Future<(List<String>, bool)> pasteOf(
    Map<String, Object> board, {
    bool command = true,
  }) async {
    panel.text.clear();
    final mark = heard.length;
    await _drive.invokeMethod<void>('setPasteboard', board);
    await _drive.invokeMethod<bool>('pressCmdV', {
      'view': view,
      'command': command,
    });
    await Future<void>.delayed(const Duration(milliseconds: 300));
    await _frames();
    final lines = _since(mark);
    return (
      lines.where((line) => line.contains('pasted')).toList(),
      lines.contains('view $view paste key went on'),
    );
  }

  final names = files.map((path) => _asGiven(path).split('/').last);
  var (lines, wentOn) = await pasteOf({'paths': files});
  _check(
    'view $view: Cmd+V of files gives them, with their paths, and the key stops there',
    lines.length == 1 &&
        lines.single ==
            'view $view pasted ${names.map((name) => '$name null true').join(', ')}' &&
        !wentOn &&
        pasted.last.map((file) => file.path).join('|') ==
            files.map(_asGiven).join('|'),
    '$lines $wentOn',
  );

  (lines, wentOn) = await pasteOf({'paths': files, 'text': names.join('\r')});
  _check(
    'view $view: Cmd+V of files with their names as text, as Finder copies them, gives the files',
    lines.length == 1 && !wentOn,
    '$lines $wentOn',
  );

  // Text written precomposed (`Ñandú` as one letter and one more), as a person's text usually is, names the same files.
  (lines, wentOn) = await pasteOf({
    'paths': files,
    'text': files.map((path) => path.split('/').last).join('\r'),
  });
  _check(
    'view $view: Cmd+V of files with their names written precomposed gives the files',
    lines.length == 1 && !wentOn,
    '$lines $wentOn',
  );

  (lines, wentOn) = await pasteOf({'paths': files, 'text': 'a note'});
  _check(
    'view $view: Cmd+V of files with other text goes on to the field, gives nothing',
    lines.isEmpty && wentOn,
    '$lines $wentOn',
  );

  (lines, wentOn) = await pasteOf({'png': png});
  final pngBytes = lines.length == 1
      ? await pasted.last.single.readAsBytes()
      : Uint8List(0);
  _check(
    'view $view: Cmd+V of a PNG gives image.png, its bytes as they were',
    lines.length == 1 &&
        lines.single == 'view $view pasted image.png image/png false' &&
        !wentOn &&
        _same(pngBytes, png),
    '$lines $wentOn',
  );

  (lines, wentOn) = await pasteOf({'png': png, 'tiff': true});
  final decoded = lines.length == 1
      ? _sizeAndGreen(await pasted.last.single.readAsBytes())
      : '';
  _check(
    'view $view: Cmd+V of a TIFF gives a PNG of it',
    lines.length == 1 && !wentOn && decoded == '3x3 true',
    '$lines $wentOn $decoded',
  );

  (lines, wentOn) = await pasteOf({'text': 'plain words'});
  _check(
    'view $view: Cmd+V of text alone goes on to the field',
    lines.isEmpty && wentOn,
    '$lines $wentOn',
  );

  (lines, wentOn) = await pasteOf({'text': 'cells', 'png': png, 'tiff': true});
  _check(
    'view $view: Cmd+V of text and a picture goes on to the field, gives no picture',
    lines.isEmpty && wentOn,
    '$lines $wentOn',
  );

  (lines, wentOn) = await pasteOf({'paths': files}, command: false);
  _check('view $view: Ctrl+V is no paste on a Mac', lines.isEmpty, '$lines');

  // A paste button: clipboardFiles from the panel's click, with the focus outside every FilePasteArea.
  Future<List<WindowFile>> button(Map<String, Object> board) async {
    await _drive.invokeMethod<void>('setPasteboard', board);
    FocusManager.instance.primaryFocus?.unfocus();
    await _frames();
    return panel.readClipboard!();
  }

  var read = await button({'paths': files});
  _check(
    'view $view: clipboardFiles with the focus on no area gives the files, with their paths',
    read.map((file) => file.path).join('|') == files.map(_asGiven).join('|'),
    '${read.map((file) => file.path)}',
  );
  read = await button({'png': png});
  _check(
    'view $view: clipboardFiles of a PNG gives image.png, its bytes as they were',
    read.length == 1 &&
        read.single.name == 'image.png' &&
        _same(await read.single.readAsBytes(), png),
    '${read.map((file) => file.name)}',
  );
  read = await button({'text': 'plain words'});
  _check(
    'view $view: clipboardFiles of text alone gives nothing',
    read.isEmpty,
    '${read.map((file) => file.name)}',
  );
}

/// Whether caney's drop view is over [view] within 10 seconds: the plug-in answers its channel after the first frames, and the
/// areas attach then.
Future<bool> _attached(int view) async {
  final end = DateTime.now().add(const Duration(seconds: 10));
  while (DateTime.now().isBefore(end)) {
    if (await _drive.invokeMethod<bool>('hasDropView', {'view': view}) ==
        true) {
      return true;
    }
    await Future<void>.delayed(const Duration(milliseconds: 50));
  }
  return false;
}

/// Three files made in [folder], one with a name that is not ASCII; their paths.
List<String> _files(Directory folder) => [
  for (final name in ['a.txt', 'Ñandú 日本 ✓.txt', 'b c.pdf'])
    (File(
      '${folder.path}/$name',
    )..writeAsStringSync('caney $name')).resolveSymbolicLinksSync(),
];

/// Under `restart_macos.sh`: at each start opens the second window and says so in `starts.txt`; after the restarts asked for
/// (CANEY_DESKTOP_RESTARTS, 3 by default), checks drops and pastes in both windows and closes the app.
Future<void> runMacRestartCheck(String folderPath) async {
  final folder = Directory(folderPath)..createSync(recursive: true);
  final starts = File('${folder.path}/starts.txt');
  final start = starts.existsSync() ? starts.readAsLinesSync().length + 1 : 1;
  final restarts =
      int.tryParse(Platform.environment['CANEY_DESKTOP_RESTARTS'] ?? '') ?? 3;
  WidgetsBinding.instance.focusManager.lifecyclePolicy = .keepFocused;
  await _until(() => panels.isNotEmpty);
  await _frames(5);
  final handle = panels[panels.keys.first]!.openWindow!();
  await _until(() => panels.length == 2);
  await _frames(10);
  if (start <= restarts) {
    await _noticeBeforeRestart(start);
    starts.writeAsStringSync(
      'ready $start $pid ${panels.length}\n',
      mode: FileMode.append,
      flush: true,
    );
    return;
  }
  _results = File('${folder.path}/results.txt')..writeAsStringSync('');
  try {
    _line('NOTE start $start, after $restarts restarts');
    _check('the second window opens again', handle != null);
    final windows = await _drive.invokeMethod<int>('flutterWindows');
    _check(
      'the app has its two windows, none left from an earlier start',
      windows == 2,
      '$windows',
    );
    final files = Directory('${folder.path}/files')..createSync();
    final paths = _files(files);
    for (final view in panels.keys.toList()) {
      _check(
        'view $view: caney\'s drop view is over it',
        await _attached(view),
      );
      await _drops(view, paths, 'after the restarts');
      await _pastes(view, paths);
      await _sessionDrops(view, paths);
    }
    await _noticesAfterRestarts();
  } catch (error, stack) {
    _check('the checks ran to the end', false, '$error\n$stack');
  }
  _check(
    'every frame waited for came',
    _framesMissed == 0,
    '$_framesMissed missed',
  );
  _line('DONE $_passed passed, $_failed failed');
  await _drive.invokeMethod<void>('end');
  await _drive.invokeMethod<void>('close', {'view': panels.keys.first});
}

/// Runs the checks and closes the app.
Future<void> runMacChecks(String folderPath) async {
  final folder = Directory(folderPath)..createSync(recursive: true);
  _results = File('${folder.path}/results.txt')..writeAsStringSync('');
  WidgetsBinding.instance.focusManager.lifecyclePolicy = .keepFocused;
  try {
    _line(
      'NOTE pastes read a pasteboard of the driver\'s, and the field\'s own text paste is not seen',
    );
    await _until(() => panels.isNotEmpty);
    await _frames(5);
    _check(
      'caney\'s drop view is over the first view',
      await _attached(panels.keys.first),
    );
    final files = Directory('${folder.path}/files')..createSync();
    final paths = _files(files);
    final first = panels.keys.single;
    final handle = panels[first]!.openWindow!();
    _check('a second window opens', handle != null);
    await _until(() => panels.length == 2);
    await _frames(10);
    final second = panels.keys.firstWhere((view) => view != first);

    await _drops(first, paths, 'first');
    await _drops(second, paths, 'second');
    await _droppedFiles(first, paths);
    await _folderDrop(first, files.path);
    await _pastes(first, paths);
    await _pastes(second, paths);
    await _sessionDrops(first, paths);
    await _sessionDrops(second, paths);

    await _notices(first, second);

    // The app's onFiles closes the window the drop is on, inside the drop.
    onDropped = (view) {
      if (view == second) handle!.close();
    };
    final at = _point(panels[second]!.inner);
    var got = await _drag(
      second,
      [(0, at, 1), (3, at, 1)],
      paths: [paths.first],
    );
    onDropped = null;
    _check(
      'a drop whose onFiles closes its window is taken',
      got.length == 2 && got[1] == 1,
      '$got',
    );
    await _until(() => panels.length == 1);
    await _frames(5);
    _check('the second window is gone', panels.length == 1);

    // The app's onFiles takes away every area of the first window: its drop view goes with the frame after.
    onDropped = (view) => withoutAreas.value = {first};
    final firstAt = _point(panels[first]!.inner);
    got = await _drag(
      first,
      [(0, firstAt, 1), (3, firstAt, 1)],
      paths: [paths.first],
    );
    onDropped = null;
    await _frames(5);
    final still = await _drive.invokeMethod<bool>('hasDropView', {
      'view': first,
    });
    _check(
      'a drop whose onFiles takes the window\'s areas away is taken, and the drop view goes after',
      got[1] == 1 && still == false,
      '$got $still',
    );
    withoutAreas.value = const {};
    await _frames(5);
    await _drops(first, paths, 'after the second window closed');

    // The app quits with a drop area in a second window: AppKit closes that window after the engine ended Dart, and the app
    // still ends with exit code 0 (check_macos.sh reads it).
    final last = panels[first]!.openWindow!();
    await _until(() => panels.length == 2);
    await _frames(5);
    final third = panels.keys.firstWhere((view) => view != first);
    _check(
      'a second window opens again, with caney\'s drop view, to be open as the app quits',
      last != null && await _attached(third),
    );

    // And with a notice of caney's shown, left to outlive it.
    final left = AppNotifier(appName: 'caney test');
    _check(
      'notices: one is shown to be there as the app quits',
      await left.show(const AppNotice(id: 'left', title: 'caney test')),
      '${left.lastProblem}',
    );
  } catch (error, stack) {
    _check('the checks ran to the end', false, '$error\n$stack');
  }
  _check(
    'every frame waited for came',
    _framesMissed == 0,
    '$_framesMissed missed',
  );
  _line('DONE $_passed passed, $_failed failed');
  await _drive.invokeMethod<void>('end');
  await _drive.invokeMethod<void>('close', {'view': panels.keys.first});
}

Future<List<String>> _centreCalls() async =>
    (await _drive.invokeListMethod<String>('centreCalls'))!;

Future<Map<Object?, Object?>> _windowState(int view) async => (await _drive
    .invokeMethod<Map<Object?, Object?>>('windowState', {'view': view}))!;

/// Waits up to [seconds] for [done], asked again every 50 ms.
Future<bool> _untilAsync(
  Future<bool> Function() done, {
  int seconds = 10,
}) async {
  final end = DateTime.now().add(Duration(seconds: seconds));
  while (!await done()) {
    if (DateTime.now().isAfter(end)) return false;
    await Future<void>.delayed(const Duration(milliseconds: 50));
  }
  return true;
}

/// `UNNotificationPresentationOptions`: banner, list and sound.
const _presentedWhole = 16 | 8 | 2;

/// Notices through caney's plug-in and a centre of the driver's, with both windows open: [main] is the main window, made in Dart.
Future<void> _notices(int main, int other) async {
  await _drive.invokeMethod<void>('centreReset');
  final notifier = AppNotifier(appName: 'caney test');
  await _frames(2);
  var calls = await _centreCalls();
  _check(
    'notices: making a notifier touches no centre',
    calls.isEmpty,
    '$calls',
  );
  final leaves = <NotifyLeave>[];
  notifier.leave.addListener(() => leaves.add(notifier.leave.value));
  _check(
    'notices: leave is notAsked until the centre has answered',
    notifier.leave.value == NotifyLeave.notAsked,
  );
  await _untilAsync(() async => (await _centreCalls()).isNotEmpty);
  await Future<void>.delayed(const Duration(milliseconds: 300));
  calls = await _centreCalls();
  _check(
    'notices: reading leave reads the settings once and puts no question',
    calls.length == 1 && calls.single == 'settings',
    '$calls',
  );
  final early = await notifier.show(
    const AppNotice(id: 'early', title: 'caney test'),
  );
  calls = await _centreCalls();
  _check(
    'notices: a show before the person was asked is false and asks nothing',
    !early &&
        !calls.contains('request') &&
        !calls.any((call) => call.startsWith('add:')),
    '$calls ${notifier.lastProblem}',
  );
  final asked = await notifier.ask();
  calls = await _centreCalls();
  _check(
    'notices: ask puts the question once and answers given',
    asked == NotifyLeave.given &&
        calls.where((call) => call == 'request').length == 1,
    '$asked $calls',
  );
  _check(
    'notices: the listeners of leave are told',
    leaves.isNotEmpty && leaves.last == NotifyLeave.given,
    '$leaves',
  );
  _check(
    'notices: the delegate the app set is still the centre\'s before the first show',
    await _drive.invokeMethod<bool>('delegateIsCaneys') == false,
  );

  final opened = <String>[];
  notifier.opened.listen(opened.add);
  final shown = await notifier.show(
    const AppNotice(id: 'one', title: 'caney test', body: 'one', silent: true),
  );
  _check('notices: show is true', shown, '${notifier.lastProblem}');
  _check(
    'notices: caney is the centre\'s delegate after its first show',
    await _drive.invokeMethod<bool>('delegateIsCaneys') == true,
  );
  var presented = -1;
  await _untilAsync(() async {
    presented = (await _drive.invokeMethod<int>('presented', {'id': 'one'}))!;
    return presented != -1;
  });
  _check(
    'notices: shown while the app is active, it is presented: banner, list and sound',
    presented == _presentedWhole,
    '$presented',
  );
  final otherOptions = await _drive.invokeMethod<int>('presentOther', {
    'identifier': 'app.other',
  });
  await _drive.invokeMethod<bool>('respond', {'identifier': 'app.other'});
  final heard = (await _drive.invokeListMethod<String>('appsOwnHeard'))!;
  _check(
    'notices: the app\'s own notice goes to the app\'s delegate, as it answers',
    otherOptions == 8 &&
        heard.contains('present:app.other') &&
        heard.contains('receive:app.other'),
    '$otherOptions $heard',
  );

  // A click while the main window is miniaturized and the second is in front.
  await _drive.invokeMethod<void>('front', {'view': other});
  await _drive.invokeMethod<void>('miniaturize', {'view': main});
  final miniaturized = await _untilAsync(
    () async => (await _windowState(main))['miniaturized'] == true,
  );
  await _drive.invokeMethod<void>('front', {'view': other});
  _line(
    'NOTE before the click: main ${await _windowState(main)}, second ${await _windowState(other)}',
  );
  await _drive.invokeMethod<bool>('respond', {'id': 'one'});
  final told = await _until(() => opened.isNotEmpty);
  // The window is key at once and leaves the Dock in an animation; isMiniaturized is false when that ends.
  await _untilAsync(() async {
    final state = await _windowState(main);
    return state['key'] == true && state['miniaturized'] == false;
  }, seconds: 5);
  var mainState = await _windowState(main);
  var otherState = await _windowState(other);
  _check(
    'notices: a click with the main window miniaturized gives the id',
    miniaturized && told && opened.first == 'one',
    '$miniaturized $opened',
  );
  _check(
    'notices: and the main window is back, key and main, the second not key',
    mainState['miniaturized'] == false &&
        mainState['visible'] == true &&
        mainState['key'] == true &&
        mainState['main'] == true &&
        otherState['key'] == false,
    'main $mainState, second $otherState',
  );
  await _drive.invokeMethod<bool>('respond', {'id': 'one'});
  await Future<void>.delayed(const Duration(seconds: 1));
  _check('notices: the id is given once', opened.length == 1, '$opened');

  // A click while the second window is in front.
  await notifier.show(const AppNotice(id: 'two', title: 'caney test'));
  await _drive.invokeMethod<void>('front', {'view': other});
  await _untilAsync(() async => (await _windowState(other))['key'] == true);
  await _drive.invokeMethod<bool>('respond', {'id': 'two'});
  await _until(() => opened.length == 2);
  await _untilAsync(
    () async => (await _windowState(main))['key'] == true,
    seconds: 5,
  );
  mainState = await _windowState(main);
  otherState = await _windowState(other);
  _check(
    'notices: a click with the second window in front gives the id, the main window key and main',
    opened.length == 2 &&
        opened.last == 'two' &&
        mainState['key'] == true &&
        mainState['main'] == true &&
        otherState['key'] == false,
    '$opened main $mainState, second $otherState',
  );

  await notifier.show(const AppNotice(id: 'three', title: 'caney test'));
  await _drive.invokeMethod<bool>('respond', {'id': 'three', 'dismiss': true});
  await Future<void>.delayed(const Duration(seconds: 1));
  _check('notices: a dismissal is not a click', opened.length == 2, '$opened');
  await _drive.invokeMethod<void>('centreReset');
  notifier.withdraw('three');
  await Future<void>.delayed(const Duration(milliseconds: 300));
  calls = await _centreCalls();
  _check(
    'notices: withdraw takes the notice away',
    calls.length == 1 &&
        calls.single.startsWith('remove:') &&
        calls.single.endsWith(':three'),
    '$calls',
  );

  leaves.clear();
  await _drive.invokeMethod<void>('centreStatus', {'status': 1});
  await _drive.invokeMethod<void>('becomeActive');
  await _until(() => leaves.isNotEmpty);
  await _drive.invokeMethod<void>('centreStatus', {'status': 2});
  await _drive.invokeMethod<void>('becomeActive');
  await _until(() => leaves.length >= 2);
  _check(
    'notices: a change of the settings is read as the app becomes active, and told',
    leaves.length == 2 &&
        leaves.first == NotifyLeave.refused &&
        leaves.last == NotifyLeave.given,
    '$leaves',
  );

  await notifier.show(const AppNotice(id: 'four', title: 'caney test'));
  await _drive.invokeMethod<void>('centreReset');
  notifier.dispose();
  await Future<void>.delayed(const Duration(milliseconds: 300));
  calls = await _centreCalls();
  _check(
    'notices: dispose withdraws what it showed',
    calls.any((call) => call.startsWith('remove:') && call.endsWith(':four')),
    '$calls',
  );
}

/// Under `restart_macos.sh`, at a start before the last: shows the notice `restart-<start>`, to be clicked after the restarts.
Future<void> _noticeBeforeRestart(int start) async {
  final notifier = AppNotifier(appName: 'caney test');
  await notifier.ask();
  await notifier.show(AppNotice(id: 'restart-$start', title: 'caney test'));
}

/// After the restarts: a click on a notice an earlier isolate showed gives nothing here, and one of this isolate's gives its id.
Future<void> _noticesAfterRestarts() async {
  final notifier = AppNotifier(appName: 'caney test');
  final opened = <String>[];
  notifier.opened.listen(opened.add);
  _check(
    'notices: leave is given after the restarts',
    await notifier.ask() == NotifyLeave.given,
    '${notifier.lastProblem}',
  );
  await _drive.invokeMethod<bool>('respond', {'id': 'restart-1'});
  await Future<void>.delayed(const Duration(seconds: 1));
  _check(
    'notices: a click on a notice of an earlier isolate gives nothing',
    opened.isEmpty,
    '$opened',
  );
  _check(
    'notices: a show after the restarts is true',
    await notifier.show(const AppNotice(id: 'after', title: 'caney test')),
    '${notifier.lastProblem}',
  );
  await _drive.invokeMethod<bool>('respond', {'id': 'after'});
  await _until(() => opened.isNotEmpty);
  await Future<void>.delayed(const Duration(seconds: 1));
  _check(
    'notices: a click after the restarts gives its id once',
    opened.length == 1 && opened.single == 'after',
    '$opened',
  );
  notifier.dispose();
}

/// With CANEY_DESKTOP_NOTIFY on macOS: reads the real centre's settings (`getNotificationSettings`, nothing else: no question is
/// put), writes them and what `leave` makes of them in `results.txt`, and closes the app.
Future<void> runMacNoticeRead(String folderPath) async {
  final folder = Directory(folderPath)..createSync(recursive: true);
  _results = File('${folder.path}/results.txt')..writeAsStringSync('');
  try {
    await _until(() => panels.isNotEmpty);
    final notifier = AppNotifier(appName: 'caney test');
    final first = notifier.leave.value;
    final raw = await MacPluginNotices().settings();
    await _until(
      () => notifier.leave.value != first,
      within: const Duration(seconds: 3),
    );
    _line('NOTE leave before the first answer: ${first.name}');
    _line('NOTE getNotificationSettings: $raw');
    _line('NOTE leave: ${notifier.leave.value.name}');
    _check(
      'notices: the real centre answered its settings',
      raw.unavailable == null,
      '$raw',
    );
    notifier.dispose();
  } catch (error, stack) {
    _check('the read ran to the end', false, '$error\n$stack');
  }
  _line('DONE $_passed passed, $_failed failed');
  await _drive.invokeMethod<void>('close', {'view': panels.keys.first});
}

/// With CANEY_DESKTOP_NOTIFY and CANEY_DESKTOP_NOTIFY_ASK on macOS: the real centre, with a person at the screen. macOS puts its
/// question, and each `WAIT` line of `results.txt` says what the person does next, within five minutes. Takes its notices away
/// and closes the app at the end; the person's answer stays macOS'.
Future<void> runMacNoticeAsk(String folderPath) async {
  const patience = Duration(minutes: 5);
  final folder = Directory(folderPath)..createSync(recursive: true);
  _results = File('${folder.path}/results.txt')..writeAsStringSync('');
  Future<List<String>> delivered() async =>
      (await _drive.invokeListMethod<String>('delivered'))!;
  try {
    await _until(() => panels.isNotEmpty);
    final view = panels.keys.first;
    Future<Map<String, bool>> state() async => (await _drive
        .invokeMapMethod<String, bool>('windowState', {'view': view}))!;
    final notifier = AppNotifier(appName: 'caney test');
    final opened = <String>[];
    notifier.opened.listen(opened.add);
    await _untilAsync(
      () async => (await MacPluginNotices().settings()).unavailable == null,
    );
    await Future<void>.delayed(const Duration(seconds: 1));
    _line('NOTE leave before: ${notifier.leave.value.name}');
    if (notifier.leave.value == NotifyLeave.notAsked) {
      _check(
        'a show before the person was asked is false',
        !await notifier.show(const AppNotice(id: 'early', title: 'early')),
      );
      _line('WAIT allow the notifications in the question of macOS');
    }
    final asked = await notifier.ask().timeout(
      patience,
      onTimeout: () => notifier.leave.value,
    );
    _check(
      'the person\'s leave is given',
      asked == NotifyLeave.given,
      '${asked.name}: ${notifier.lastProblem}',
    );

    /// Shows [id] with [show], waits for the person's click on it and says how the window came back.
    Future<void> clicked(
      String id,
      String how,
      Future<bool> Function(AppNotice notice) show,
    ) async {
      final shown = await show(
        AppNotice(id: id, title: 'caney test: $id', body: how),
      );
      _check('$id: show is true', shown, '${notifier.lastProblem}');
      if (!shown) return;
      _check(
        '$id: the centre holds it',
        await _untilAsync(
          () async => (await delivered()).contains('caney.notice:$id'),
        ),
        '${await delivered()}',
      );
      _line('WAIT click the notice "caney test: $id"');
      await _until(() => opened.contains(id), within: patience);
      await Future<void>.delayed(const Duration(seconds: 1));
      final now = await state();
      _check(
        '$id: a click gives its id once',
        opened.where((each) => each == id).length == 1,
        '$opened',
      );
      _check(
        '$id: the main window is in front with the focus',
        now['active']! &&
            now['key']! &&
            now['visible']! &&
            !now['miniaturized']!,
        '$now',
      );
    }

    if (asked == NotifyLeave.given) {
      await _drive.invokeMethod<void>('front', {'view': view});
      await clicked('looked-at', 'the app is in front', notifier.show);

      // A notice of the same id replaces it, and a withdrawal takes it away.
      await notifier.show(
        const AppNotice(id: 'gone', title: 'caney test: first', silent: true),
      );
      await notifier.show(
        const AppNotice(id: 'gone', title: 'caney test: second', silent: true),
      );
      await _untilAsync(
        () async => (await delivered()).contains('caney.notice:gone'),
      );
      final held = await delivered();
      _check(
        'gone: the same id is one notice',
        held.where((each) => each == 'caney.notice:gone').length == 1,
        '$held',
      );
      notifier.withdraw('gone');
      _check(
        'gone: a withdrawal takes it out of the centre',
        await _untilAsync(
          () async => !(await delivered()).contains('caney.notice:gone'),
        ),
      );

      final attended = AppWindows.of(panels.values.first.inner.currentContext!)
          .attended;
      final away = NotifyWhenAway(notifier: notifier, attended: attended);
      await _drive.invokeMethod<void>('hide');
      _check(
        'hidden: no window is looked at',
        await _until(() => !attended.value),
      );
      await clicked('hidden', 'the app is hidden', away.show);
      _check('hidden: a window is looked at again', attended.value);

      await _drive.invokeMethod<void>('miniaturize', {'view': view});
      await _drive.invokeMethod<void>('hide');
      await _until(() => !attended.value);
      await clicked('miniaturized', 'the window is in the Dock', away.show);
      away.dispose();
    }
    AppNotifier.forget(appName: 'caney test');
    _check(
      'forget leaves nothing in the centre',
      await _untilAsync(() async => (await delivered()).isEmpty),
      '${await delivered()}',
    );
    notifier.dispose();
  } catch (error, stack) {
    _check('the check ran to the end', false, '$error\n$stack');
  }
  _line('DONE $_passed passed, $_failed failed');
  await _drive.invokeMethod<void>('close', {'view': panels.keys.first});
}
