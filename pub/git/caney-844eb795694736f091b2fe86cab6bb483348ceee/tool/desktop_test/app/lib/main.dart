// A desktop app of two windows, each drawing the same panel: drop areas, a field that takes pasted files, and a button for each
// call of `package:caney/window_files.dart`. What happened is written under the buttons.
//
//   flutter build windows        (or: flutter build macos, flutter build linux)
//
// With CANEY_DESKTOP_CHECK set to a folder, it checks drops and pastes in both windows by itself and writes what it found there
// (`check.dart`, run by `tool/desktop_test/check.ps1`; on macOS `check_macos.dart`, run by `check_macos.sh`; on Linux it is driven
// from outside and says what it saw, `check_linux.dart`, run by `check_linux.sh`). With
// CANEY_DESKTOP_RESTART set to a folder, it opens its second window at each start and, after the restarts asked for, drops files
// on each window and pastes in it (`restart.ps1` runs it under `flutter run`, `restart_macos.sh` under `flutter attach`).
// With CANEY_DESKTOP_NOTIFY set to a folder, it checks notices (`notify_check.dart`; `tool/desktop_test/notify.ps1` runs it); on
// macOS it only reads the real centre's settings (`check_macos.dart`, `runMacNoticeRead`; `check_macos.sh --centre` runs it), or,
// with CANEY_DESKTOP_NOTIFY_ASK too, asks a person at the screen for leave and for clicks (`runMacNoticeAsk`; `--ask`).
// With CANEY_DESKTOP_FULLSCREEN set to a folder, its windows go full screen and back (`fullscreen_check.dart`).
// With CANEY_DESKTOP_CLOSE set to a folder, its windows ask before they close (`close_check.dart`, Windows).
// With CANEY_DESKTOP_END set to a folder, it ends as CANEY_DESKTOP_END_HOW says (`end_check.dart`, Windows; `end.ps1`).
// With CANEY_DESKTOP_LIFE set to a folder, it lives on with no window, started as CANEY_DESKTOP_LIFE_START says (`life_check.dart`, Windows and
// Linux, and macOS to minimise; `life.ps1`, `tray_linux.py`).
// With CANEY_DESKTOP_TRAY set to a folder, it is an app in the tray that runs once (`tray_check.dart`; `tray.ps1`, `one_app.ps1`, `tray_linux.py`).
// With CANEY_DESKTOP_ANYWHERE set to a folder, it has a key that works in every program and a quick window (`anywhere_check.dart`; `anywhere.ps1`,
// `tray_linux.py`).
// With CANEY_DESKTOP_PLACES set to a folder, its windows open again where they were (`places_check.dart`).
// With CANEY_DESKTOP_PLACE set to a folder, its windows open in places asked for and are moved (`place_check.dart`; `place.ps1`,
// `check_linux.sh --only place`, `check_macos.sh --only place`).
// With CANEY_DESKTOP_OPENING set to a folder, it opens and resizes windows while frames are drawn (`opening_check.dart`, Windows;
// `opening.ps1`).
// With CANEY_DESKTOP_CLIPBOARD set to a folder, it reads, writes and watches the clipboard as commands there say
// (`clipboard_check.dart`, macOS and Windows).
// With CANEY_DESKTOP_PERSON set to a folder, it writes down what it is told as the person locks the screen and comes back
// (`person_check.dart`, Windows; `person.ps1`).
// With CANEY_DESKTOP_INPUT set, its windows hold the system's keys and the pointer (`input_check.dart`; CANEY_DESKTOP_CHECK names its
// folder).
// With CANEY_DESKTOP_TERMINAL set, each of its windows has a terminal (`terminal_check.dart`; the same folder).
// With CANEY_DESKTOP_FILES set to a folder, its windows open and save files as commands there say (`files_check.dart`, Windows;
// `files.ps1`).
// CANEY_DESKTOP_AREAS=none draws no drop or paste area. CANEY_DESKTOP_MAIN=dart makes the main window in Dart
// (`WindowsHost.run(mainWindow:)`), as is always done on macOS; the runner then starts the engine with no view of its own.
import 'dart:io';

import 'package:caney/caney.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'anywhere_check.dart';
import 'check.dart';
import 'check_linux.dart';
import 'check_macos.dart';
import 'clipboard_check.dart';
import 'close_check.dart';
import 'end_check.dart';
import 'files_check.dart';
import 'fullscreen_check.dart';
import 'input_check.dart';
import 'life_check.dart';
import 'notify_check.dart';
import 'opening_check.dart';
import 'person_check.dart';
import 'place_check.dart';
import 'places_check.dart';
import 'terminal_check.dart';
import 'tray_check.dart';

/// Whether the panels draw their drop and paste areas.
final drawAreas = Platform.environment['CANEY_DESKTOP_AREAS'] != 'none';

const _macMainWindow = MainWindow(
  size: Size(800, 600),
  title: 'caney desktop test',
);

/// Whether the app makes its main window in Dart.
final dartMainWindow = Platform.environment['CANEY_DESKTOP_MAIN'] == 'dart';

final _mainWindow = dartMainWindow
    ? const MainWindow(size: Size(1280, 720), title: 'caney_desktop_test')
    : null;

void _run() => WindowsHost.run(const _App(), mainWindow: _mainWindow);

void main(List<String> args) {
  final close = Platform.environment['CANEY_DESKTOP_CLOSE'];
  if (close != null) {
    WindowsHost.run(
      closeApp(),
      mainWindow: dartMainWindow
          ? const MainWindow(size: Size(500, 400), title: 'caney close main')
          : null,
    );
    runCloseCheck(
      close,
      main: dartMainWindow ? 'caney close main' : 'caney_desktop_test',
      dartMain: dartMainWindow,
    );
    return;
  }
  final end = Platform.environment['CANEY_DESKTOP_END'];
  if (end != null) {
    final main = Platform.environment['CANEY_DESKTOP_MAIN'];
    return runEndCheck(end, dartMain: main == 'dart' || main == 'stock');
  }
  final tray = Platform.environment['CANEY_DESKTOP_TRAY'];
  if (tray != null) {
    runTrayCheck(tray, args);
    return;
  }
  final anywhere = Platform.environment['CANEY_DESKTOP_ANYWHERE'];
  if (anywhere != null) {
    runAnywhereCheck(anywhere, args);
    return;
  }
  final life = Platform.environment['CANEY_DESKTOP_LIFE'];
  if (life != null) {
    final how = Platform.environment['CANEY_DESKTOP_LIFE_START'] ?? 'window';
    final (main, places) = lifeMain(life, how);
    WindowsHost.run(lifeApp(how), mainWindow: main, places: places);
    runLifeCheck(life, how);
    return;
  }
  final files = Platform.environment['CANEY_DESKTOP_FILES'];
  if (files != null) {
    final kept = Platform.environment['CANEY_DESKTOP_MAIN'] == 'kept';
    final hides = Platform.environment['CANEY_DESKTOP_MAIN'] == 'hides';
    return runFilesCheck(
      files,
      dartMain: dartMainWindow || kept || hides,
      kept: kept,
      hides: hides,
    );
  }
  final fullscreen = Platform.environment['CANEY_DESKTOP_FULLSCREEN'];
  if (fullscreen != null) {
    WindowsHost.run(
      fullscreenApp(),
      mainWindow: const MainWindow(
        size: Size(700, 500),
        title: 'caney full screen check',
      ),
    );
    runFullscreenCheck(fullscreen);
    return;
  }
  final opening = Platform.environment['CANEY_DESKTOP_OPENING'];
  if (opening != null) return runOpeningCheck(opening, _mainWindow);
  final place = Platform.environment['CANEY_DESKTOP_PLACE'];
  if (place != null) {
    return runPlaceCheck(
      place,
      Platform.isMacOS ? _macMainWindow : _mainWindow,
    );
  }
  final places = Platform.environment['CANEY_DESKTOP_PLACES'];
  if (places != null) return runPlacesCheck(places);
  final clipboard = Platform.environment['CANEY_DESKTOP_CLIPBOARD'];
  if (clipboard != null) return runClipboardCheck(clipboard);
  final person = Platform.environment['CANEY_DESKTOP_PERSON'];
  if (person != null) return runPersonCheck(person);
  final notify = Platform.environment['CANEY_DESKTOP_NOTIFY'];
  if (notify != null && Platform.isMacOS) {
    WindowsHost.run(const _App(), mainWindow: _macMainWindow);
    if (Platform.environment['CANEY_DESKTOP_NOTIFY_ASK'] != null) {
      runMacNoticeAsk(notify);
    } else {
      runMacNoticeRead(notify);
    }
    return;
  }
  if (notify != null) {
    if (Platform.environment['CANEY_DESKTOP_NOTIFY_CHILD'] != null) {
      _run();
      runNotifyChild(notify);
      return;
    }
    // Made before the first window, as an app may make it in main().
    final early = notifierBeforeWindow();
    _run();
    runNotifyChecks(notify, early);
    return;
  }
  final restart = Platform.environment['CANEY_DESKTOP_RESTART'];
  if (restart != null && Platform.isMacOS) {
    prepareMacChecks();
    WindowsHost.run(const _App(), mainWindow: _macMainWindow);
    runMacRestartCheck(restart);
    return;
  }
  if (restart != null) {
    prepareChecks();
    _run();
    runRestartCheck(restart);
    return;
  }
  final folder = Platform.environment['CANEY_DESKTOP_CHECK'];
  if (folder != null &&
      Platform.environment['CANEY_DESKTOP_TERMINAL'] != null) {
    WindowsHost.run(terminalApp(), mainWindow: _mainWindow);
    runTerminalCheck(folder);
    return;
  }
  if (folder != null && Platform.environment['CANEY_DESKTOP_INPUT'] != null) {
    WindowsHost.run(inputApp(), mainWindow: _mainWindow);
    runInputCheck(folder);
    return;
  }
  if (Platform.isLinux) {
    _run();
    if (folder != null) runLinuxChecks(folder);
    return;
  }
  if (Platform.isMacOS) {
    // The runner makes no view (macos/Runner/AppDelegate.swift): the main window is made here, as Flutter's windowing asks.
    if (folder != null) prepareMacChecks();
    WindowsHost.run(const _App(), mainWindow: _macMainWindow);
    if (folder != null) runMacChecks(folder);
    return;
  }
  if (folder != null) prepareChecks();
  _run();
  if (folder != null) runChecks(folder);
}

final class _App extends StatelessWidget {
  const _App();

  @override
  Widget build(BuildContext context) => WidgetsApp(
    color: const Color(0xFF204060),
    debugShowCheckedModeBanner: false,
    pageRouteBuilder: <T>(settings, builder) => PageRouteBuilder<T>(
      settings: settings,
      pageBuilder: (context, _, _) => builder(context),
    ),
    home: const _Panel(),
  );
}

const _style = TextStyle(fontSize: 14, color: Color(0xFF000000));

/// What one window's panel holds, for the checks: its areas, its field, and a way to open the second window.
final class Panel {
  Panel(this.viewId);

  final int viewId;
  final outer = GlobalKey(debugLabel: 'outer');
  final inner = GlobalKey(debugLabel: 'inner');
  final hidden = GlobalKey(debugLabel: 'hidden');
  final field = FocusNode(debugLabel: 'field');
  final fieldBox = GlobalKey(debugLabel: 'field box');
  final text = TextEditingController();
  AppWindowHandle? Function()? openWindow;

  /// What the panel's "paste files" button reads: `clipboardFiles` in this view.
  Future<List<WindowFile>> Function()? readClipboard;
}

/// The panels drawn now, by view.
final panels = <int, Panel>{};

/// What the areas heard, in order: `view 1 inner over true`, `view 1 inner dropped a.txt`.
final heard = <String>[];

/// Whether each panel adds the pointer's point to [heard] as it moves (`view 1 hover 12.0 40.0`).
var logHover = false;

final class _Panel extends StatefulWidget {
  const _Panel();

  @override
  State<_Panel> createState() => _PanelState();
}

final class _PanelState extends State<_Panel> {
  String _said = 'nothing yet';
  Panel? _panel;

  @override
  void initState() {
    super.initState();
    withoutAreas.addListener(_areasChanged);
  }

  void _areasChanged() => setState(() {});

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final view = View.of(context).viewId;
    if (_panel?.viewId != view) {
      _panel = Panel(view);
      panels[view] = _panel!;
    }
    _panel!.readClipboard = () => clipboardFiles(context);
    _panel!.openWindow = () => AppWindows.of(context).open(
      WindowRequest(
        kind: 'panel',
        title: 'caney files',
        size: const Size(640, 520),
        builder: (_) => const _App(),
      ),
    );
  }

  @override
  void dispose() {
    withoutAreas.removeListener(_areasChanged);
    final panel = _panel!;
    if (identical(panels[panel.viewId], panel)) panels.remove(panel.viewId);
    panel.field.dispose();
    panel.text.dispose();
    super.dispose();
  }

  void _say(String text) {
    if (mounted) setState(() => _said = text);
  }

  Widget _button(String label, VoidCallback onTap) => GestureDetector(
    onTap: onTap,
    child: Container(
      padding: const EdgeInsets.all(8),
      color: const Color(0xFFDDDDDD),
      child: Text(label, style: _style),
    ),
  );

  Widget _area(String name, Key key, Color colour, Widget child) =>
      !drawAreas || withoutAreas.value.contains(_panel!.viewId)
      ? KeyedSubtree(key: key, child: child)
      : FileDropArea(
          key: key,
          onFiles: (files) {
            dropped.add(files);
            final names = files.map((file) => file.name).join(', ');
            heard.add('view ${_panel!.viewId} $name dropped $names');
            _say('$name: dropped $names');
            onDropped?.call(_panel!.viewId);
          },
          builder: (context, over, child) {
            heard.add('view ${_panel!.viewId} $name over $over');
            return ColoredBox(
              color: over ? const Color(0xFF88CC88) : colour,
              child: child,
            );
          },
          child: child,
        );

  Future<void> _pick(bool multiple) async {
    final answer = await pickFiles(context, multiple: multiple);
    _say(switch (answer) {
      PickedFiles(:final files) =>
        'picked ${[for (final file in files) '${file.name} (${file.size} bytes) ${file.path}'].join(', ')}',
      PickCancelled() => 'cancelled',
      PickRefused() => 'refused',
    });
  }

  Future<void> _save({String? folder}) async {
    final answer = await saveFile(
      context,
      name: 'caney saved.txt',
      bytes: Uint8List.fromList('saved by caney\n'.codeUnits),
      mimeType: 'text/plain',
      folder: folder,
    );
    _say(switch (answer) {
      Saved(:final path) => 'saved ${path ?? 'somewhere'}',
      SaveCancelled() => 'cancelled',
      SaveRefused() => 'refused',
    });
  }

  @override
  Widget build(BuildContext context) {
    final panel = _panel!;
    return Listener(
      onPointerHover: (event) {
        if (!logHover) return;
        final at = event.localPosition;
        heard.add('view ${panel.viewId} hover ${at.dx} ${at.dy}');
      },
      child: ColoredBox(
        color: const Color(0xFFFFFFFF),
        child: Padding(
          padding: const EdgeInsets.all(16),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text('view ${panel.viewId}', style: _style),
              const SizedBox(height: 8),
              _area(
                'outer',
                panel.outer,
                const Color(0xFFCCDDEE),
                SizedBox(
                  height: 140,
                  child: Stack(
                    children: [
                      const Positioned(
                        left: 8,
                        bottom: 8,
                        child: Text('drop area', style: _style),
                      ),
                      Positioned(
                        left: 16,
                        top: 16,
                        width: 160,
                        height: 60,
                        child: _area(
                          'inner',
                          panel.inner,
                          const Color(0xFFAABBDD),
                          const Center(
                            child: Text('inner area', style: _style),
                          ),
                        ),
                      ),
                      // Drawn nowhere: a drop at its place goes to the area under it.
                      Positioned(
                        right: 16,
                        top: 16,
                        width: 160,
                        height: 60,
                        child: Offstage(
                          child: _area(
                            'hidden',
                            panel.hidden,
                            const Color(0xFFFF0000),
                            const SizedBox.expand(),
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
              ),
              const SizedBox(height: 8),
              // Sees a paste key that the area let go on toward the field's own paste shortcut, above it.
              Focus(
                canRequestFocus: false,
                skipTraversal: true,
                onKeyEvent: (node, event) {
                  final key = event.logicalKey;
                  if (event is KeyDownEvent &&
                      (key == LogicalKeyboardKey.keyV ||
                          key == LogicalKeyboardKey.insert)) {
                    heard.add('view ${panel.viewId} paste key went on');
                  }
                  return KeyEventResult.ignored;
                },
                child: _paste(
                  onFiles: (files) {
                    final names = [
                      for (final file in files)
                        '${file.name} ${file.mimeType} ${file.path != null}',
                    ];
                    heard.add(
                      'view ${panel.viewId} pasted ${names.join(', ')}',
                    );
                    pasted.add(files);
                    _say('pasted ${names.join(', ')}');
                  },
                  child: Container(
                    key: panel.fieldBox,
                    padding: const EdgeInsets.all(8),
                    color: const Color(0xFFEEEEEE),
                    child: EditableText(
                      controller: panel.text,
                      focusNode: panel.field,
                      style: _style,
                      cursorColor: const Color(0xFF000000),
                      backgroundCursorColor: const Color(0xFF888888),
                    ),
                  ),
                ),
              ),
              const SizedBox(height: 8),
              Wrap(
                spacing: 8,
                runSpacing: 8,
                children: [
                  _button('open a window', () {
                    if (panel.openWindow!() == null) {
                      _say(
                        'no window: ${AppWindows.of(context).lastRefusal?.name}',
                      );
                    }
                  }),
                  _button('paste files', () async {
                    final files = await clipboardFiles(context);
                    _say(
                      'clipboardFiles: ${files.map((file) => file.name).join(', ')}',
                    );
                  }),
                  _button('pick one', () => _pick(false)),
                  _button('pick several', () => _pick(true)),
                  _button(
                    'open a link',
                    () async => _say(
                      'openLink: ${await openLink(context, Uri.parse('https://example.com/'))}',
                    ),
                  ),
                  _button('open a link that comes later', () async {
                    final answer = await openLinkWhen(
                      context,
                      Future.delayed(
                        const Duration(seconds: 1),
                        () => Uri.parse('https://example.com/'),
                      ),
                    );
                    _say('openLinkWhen: $answer');
                  }),
                  _button('save (asks)', () => _save()),
                  _button(
                    'save in the temp folder',
                    () => _save(folder: Directory.systemTemp.path),
                  ),
                ],
              ),
              const SizedBox(height: 8),
              Text(_said, style: _style),
            ],
          ),
        ),
      ),
    );
  }
}

Widget _paste({
  required void Function(List<WindowFile> files) onFiles,
  required Widget child,
}) => drawAreas ? FilePasteArea(onFiles: onFiles, child: child) : child;

/// The views whose drop areas are taken away, as an app may do.
final withoutAreas = ValueNotifier<Set<int>>(const {});

/// What an area's `onFiles` does last, inside the drop's call: an app's own code, which may close the window.
void Function(int view)? onDropped;

/// The files dropped, in order.
final dropped = <List<WindowFile>>[];

/// The files pasted, in order.
final pasted = <List<WindowFile>>[];
