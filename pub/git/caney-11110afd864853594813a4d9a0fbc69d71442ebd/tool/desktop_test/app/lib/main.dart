// A desktop app of two windows, each drawing the same panel: drop areas, a field that takes pasted files, and a button for each
// call of `package:caney/window_files.dart`. What happened is written under the buttons.
//
//   flutter build windows
//
// With CANEY_DESKTOP_CHECK set to a folder, it checks drops and pastes in both windows by itself and writes what it found there
// (`check.dart`; `tool/desktop_test/check.ps1` runs it). With CANEY_DESKTOP_RESTART set to a folder, it opens its second window at each
// start and, after the restarts asked for, drops files on each window's target (`restart.ps1` runs it under `flutter run`).
// CANEY_DESKTOP_AREAS=none draws no drop or paste area.
import 'dart:io';

import 'package:caney/caney.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'check.dart';

/// Whether the panels draw their drop and paste areas.
final drawAreas = Platform.environment['CANEY_DESKTOP_AREAS'] != 'none';

void main() {
  final restart = Platform.environment['CANEY_DESKTOP_RESTART'];
  if (restart != null) {
    prepareChecks();
    WindowsHost.run(const _App());
    runRestartCheck(restart);
    return;
  }
  final folder = Platform.environment['CANEY_DESKTOP_CHECK'];
  if (folder != null) prepareChecks();
  WindowsHost.run(const _App());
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
  final text = TextEditingController();
  AppWindowHandle? Function()? openWindow;
}

/// The panels drawn now, by view.
final panels = <int, Panel>{};

/// What the areas heard, in order: `view 1 inner over true`, `view 1 inner dropped a.txt`.
final heard = <String>[];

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
    return ColoredBox(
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
                        const Center(child: Text('inner area', style: _style)),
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
                  heard.add('view ${panel.viewId} pasted ${names.join(', ')}');
                  pasted.add(files);
                  _say('pasted ${names.join(', ')}');
                },
                child: Container(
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
