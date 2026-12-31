// What the app does on Linux when CANEY_DESKTOP_CHECK names a folder: `tool/desktop_test/check_linux.dart` drives it from outside
// with a real pointer and keyboard (a compositor's seat), and this side says what the app saw and does what the driver asks.
//
// - `views.json`, written when both windows are drawn and again after each `report`: for each view its window's title and the
//   boxes of its areas and field, in the view's logical pixels;
// - `heard.txt`, a line for each thing heard as it happens: what `heard` gets (`view 1 inner over true`), the pointer's point
//   (`view 1 hover 12.0 40.0`), each file given (`file /path size 3 dir false`), a picture's first bytes, a field's text;
// - `commands.txt`, read every 50 ms, a command a line: `open`, `close V`, `close-on-drop V`, `areas V on|off`, `text V`,
//   `clear V`, `pictures`, `clipboard V` (what `clipboardFiles` gives in that view: a `file` line each, then `clipboard V N`),
//   `clip COMMAND` (`clipboard_check.dart`; each answer begins with `clip`), `report`, `quit`, and `notify ID` (shows a notice: `notice ID shown true`, then `opened ID` for each
//   time `AppNotifier.opened` gives it), `person ask` (`person IDLE LOCK SLEEP MILLISECONDS`: what `personHere` can tell, and how long
//   nobody touched it), `person listen` (then `person told EVENT` for each) and `person stop`.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:caney/caney.dart' show AppWindowHandle, WindowFile;
import 'package:caney/notify.dart';
import 'package:caney/person_here.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'clipboard_check.dart';
import 'main.dart';

late final Directory _folder;
late final File _heard;
var _heardSent = 0;
var _droppedSent = 0;
var _pastedSent = 0;
var _commandsRead = 0;
AppWindowHandle? _second;
int? _mainView;
AppNotifier? _notifier;
StreamSubscription<PersonEvent>? _personEvents;

int? get _secondView => _second == null
    ? null
    : panels.keys.where((view) => view != _mainView).firstOrNull;

// Not flushed to the disk: the driver reads what was written at once, and a busy disk would hold the app up.
void _write(String line) {
  _heard.writeAsStringSync('$line\n', mode: FileMode.append);
  _time(line);
}

// The same with the time: for a failure under a check that takes a while.
void _time(String line) => File('${_heard.parent.path}/times.txt')
    .writeAsStringSync(
      '${DateTime.now().toString().substring(11, 23)} $line\n',
      mode: FileMode.append,
    );

final _ticked = Stopwatch()..start();

void _say(List<WindowFile> files) {
  for (final file in files) {
    final path = file.path;
    final folder = path != null && FileSystemEntity.isDirectorySync(path);
    _write(
      'file ${file.name} | ${file.mimeType} | $path | size ${file.size} | dir $folder',
    );
  }
}

Map<String, Object?> _box(GlobalKey key) {
  final box = key.currentContext?.findRenderObject() as RenderBox?;
  if (box == null || !box.attached) return {'shown': false};
  final at = box.localToGlobal(Offset.zero);
  return {
    'shown': true,
    'left': at.dx,
    'top': at.dy,
    'width': box.size.width,
    'height': box.size.height,
  };
}

void _report() {
  final views = [
    for (final MapEntry(key: view, value: panel) in panels.entries)
      {
        'view': view,
        'title': view == _mainView ? 'caney_desktop_test' : 'caney files',
        'ratio': WidgetsBinding.instance.platformDispatcher
            .view(id: view)
            ?.devicePixelRatio,
        'outer': _box(panel.outer),
        'inner': _box(panel.inner),
        'hidden': _box(panel.hidden),
        'field': _box(panel.fieldBox),
      },
  ];
  final file = File('${_folder.path}/views.json.part');
  file.writeAsStringSync(jsonEncode(views));
  file.renameSync('${_folder.path}/views.json');
}

Future<void> _pictures() async {
  for (final files in pasted) {
    for (final file in files) {
      if (file.path != null) continue;
      try {
        final bytes = await file.readAsBytes();
        _write(
          'picture ${file.name} ${bytes.length} ${bytes.take(8).map((byte) => byte.toRadixString(16).padLeft(2, '0')).join()}',
        );
      } on Object catch (error) {
        _write('picture ${file.name} failed ${error.runtimeType}');
      }
    }
  }
  _write('pictures done');
}

// A paste button: clipboardFiles from the panel, with the focus outside every FilePasteArea.
Future<void> _clipboard(int view) async {
  FocusManager.instance.primaryFocus?.unfocus();
  await WidgetsBinding.instance.endOfFrame;
  final files = await panels[view]!.readClipboard!();
  _say(files);
  _write('clipboard $view ${files.length}');
}

Future<void> _notify(String id) async {
  final notifier = _notifier ??= () {
    final made = AppNotifier(
      appName: 'caney desktop test',
      appId: 'dev.caney.caney_desktop_test',
    );
    made.opened.listen((opened) => _write('opened $opened'));
    return made;
  }();
  final shown = await notifier.show(
    AppNotice(id: id, title: 'notice $id', body: 'from the check'),
  );
  _write('notice $id shown $shown${shown ? '' : ' ${notifier.lastProblem}'}');
}

Future<void> _person(String what) async {
  switch (what) {
    case 'ask':
      final reach = await personHere.reach();
      final untouched = await personHere.untouchedFor();
      _write(
        'person ${reach.idle.name} ${reach.lock} ${reach.sleep} ${untouched?.inMilliseconds}',
      );
    case 'listen':
      _personEvents = personHere.events.listen(
        (event) => _write('person told ${event.name}'),
      );
      _write('person listens');
    case 'stop':
      await _personEvents?.cancel();
      _write('person stopped');
  }
}

void _command(String line) {
  final words = line.split(' ');
  final view = words.length > 1 ? int.tryParse(words[1]) : null;
  switch (words.first) {
    case 'open':
      _second ??= panels.values.first.openWindow!();
      _write('opened');
    case 'close':
      if (view != null && view == _secondView) {
        _second?.close();
        _second = null;
      }
      _write('closed $view');
    case 'close-on-drop':
      onDropped = (dropped) {
        if (dropped == view && view == _secondView) {
          _second?.close();
          _second = null;
          _write('closed $view inside the drop');
          onDropped = null;
        }
      };
    case 'areas':
      withoutAreas.value = words[2] == 'off'
          ? {...withoutAreas.value, view!}
          : ({...withoutAreas.value}..remove(view));
      _write('areas $view ${words[2]}');
    case 'text':
      _write('text $view ${jsonEncode(panels[view]?.text.text)}');
    case 'clear':
      panels[view]?.text.clear();
      _write('cleared $view');
    case 'pictures':
      unawaited(_pictures());
    case 'clipboard':
      unawaited(_clipboard(view!));
    case 'clip':
      unawaited(
        clipboardCommand(words.sublist(1), (line) => _write('clip $line')),
      );
    case 'report':
      WidgetsBinding.instance.addPostFrameCallback((_) {
        _report();
        _write('reported');
      });
      WidgetsBinding.instance.scheduleFrame();
    case 'notify':
      unawaited(_notify(words[1]));
    case 'person':
      unawaited(_person(words[1]));
    case 'quit':
      _write('quitting');
      _notifier?.dispose();
      unawaited(SystemNavigator.pop());
  }
}

void _tick() {
  if (_ticked.elapsedMilliseconds > 1000) {
    _time('stood still for ${_ticked.elapsedMilliseconds} ms');
  }
  _ticked.reset();
  while (_heardSent < heard.length) {
    _write(heard[_heardSent++]);
  }
  while (_droppedSent < dropped.length) {
    _say(dropped[_droppedSent++]);
  }
  while (_pastedSent < pasted.length) {
    _say(pasted[_pastedSent++]);
  }
  final commands = File('${_folder.path}/commands.txt');
  if (!commands.existsSync()) return;
  final lines = commands.readAsLinesSync();
  while (_commandsRead < lines.length) {
    _command(lines[_commandsRead++]);
  }
}

/// Starts the servant of the driver in [folder]: the second window is opened and the views are reported once both are drawn.
Future<void> runLinuxChecks(String folder) async {
  _folder = Directory(folder);
  _heard = File('$folder/heard.txt')..writeAsStringSync('');
  // After a hot restart the commands already there are the earlier start's.
  final commands = File('$folder/commands.txt');
  _commandsRead = commands.existsSync() ? commands.readAsLinesSync().length : 0;
  logHover = true;
  while (panels.isEmpty) {
    await Future<void>.delayed(const Duration(milliseconds: 50));
  }
  _mainView = panels.keys.first;
  Timer.periodic(const Duration(milliseconds: 50), (_) => _tick());
  // CANEY_DESKTOP_WINDOWS=one: the main window alone, for hot restarts (Flutter's Linux windows made in Dart do not survive one).
  final windows = Platform.environment['CANEY_DESKTOP_WINDOWS'] == 'one'
      ? 1
      : 2;
  if (windows == 2) _command('open');
  while (panels.length < windows) {
    await Future<void>.delayed(const Duration(milliseconds: 50));
  }
  await Future<void>.delayed(const Duration(milliseconds: 500));
  _command('report');
}
