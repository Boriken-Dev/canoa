// The page `tool/browser_test/window_files.mjs` drives (the test app opened with `?files`): drop areas, paste areas and buttons that
// call `clipboardFiles`, `pickFiles`, `openLink`, `openLinkWhen` and `saveFile`, in the page's own view and in each window `open` opens. What the areas
// heard and what the calls returned is read back through `window.probeState()`, under `files`.
import 'dart:async';
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';
import 'dart:typed_data';

import 'package:caney/caney.dart' show viewDocument;
import 'package:caney/window_files.dart';
import 'package:flutter/widgets.dart';
import 'package:web/web.dart' as web;

final filesMode = Uri.base.queryParameters.containsKey('files');

JSObject get _globals => globalContext;

/// One view's widgets and what it was told, kept by view id.
final class FilesView {
  final keys = <String, GlobalKey>{};
  final over = <String, bool>{};
  final pasteField = TextEditingController();
  final pasteFocus = FocusNode();
  final plainField = TextEditingController();
  final plainFocus = FocusNode();
  final innerField = TextEditingController();
  final innerFocus = FocusNode();

  GlobalKey key(String name) => keys.putIfAbsent(name, GlobalKey.new);
}

final filesViews = <int, FilesView>{};
final noClick = <int, void Function(String name)>{};

/// What the areas were given, newest last: the area's name, the view it was drawn in then, and each file as read.
final heard = <Map<String, Object?>>[];

/// What each call returned.
final calls = <Map<String, Object?>>[];
final alsoWithText = ValueNotifier<bool>(false);
final moverView = ValueNotifier<int?>(null);
final _moverKey = GlobalKey();
int lateMs = 2000;
Completer<Uri>? _when;

void installFilesGlobals() {
  _globals['probeSet'] = ((JSString json) {
    final map = jsonDecode(json.toDart) as Map<String, Object?>;
    if (map['alsoWithText'] case final bool value) alsoWithText.value = value;
    if (map['lateMs'] case final num value) lateMs = value.toInt();
    if (map['mover'] case final num value) moverView.value = value.toInt();
  }).toJS;
  _globals['probeNoClick'] = ((JSString name, JSNumber view) {
    noClick[view.toDartInt]?.call(name.toDart);
  }).toJS;
  _globals['probeWhen'] = ((JSString address) {
    _when?.complete(Uri.parse(address.toDart));
  }).toJS;
  _globals['probeWhenFail'] = (() {
    _when?.completeError(StateError('the address failed'));
  }).toJS;
  _globals['probeFilesReset'] = (() {
    heard.clear();
    dragLog.clear();
    calls.clear();
  }).toJS;
}

Map<String, Object?> filesState(bool Function(int id) alive) => {
  'heard': heard,
  'events': dragLog,
  'calls': calls,
  'also': alsoWithText.value,
  'mover': moverView.value,
  'views': {
    for (final entry in filesViews.entries)
      if (alive(entry.key))
        '${entry.key}': {
          'over': entry.value.over,
          'pasteField': entry.value.pasteField.text,
          'pasteFocus': entry.value.pasteFocus.hasFocus,
          'plainFocus': entry.value.plainFocus.hasFocus,
          'rects': {
            for (final key in entry.value.keys.entries)
              key.key: _rect(key.value),
          },
        },
  },
};

Map<String, Object?>? _rect(GlobalKey key) {
  final box = key.currentContext?.findRenderObject();
  if (box is! RenderBox || !box.attached) return null;
  final at = box.localToGlobal(Offset.zero);
  return {'x': at.dx, 'y': at.dy, 'w': box.size.width, 'h': box.size.height};
}

const _style = TextStyle(fontSize: 14, color: Color(0xFF000000));

Future<void> _record(
  String area,
  BuildContext context,
  List<WindowFile> files,
) async {
  final view = View.of(context).viewId;
  final read = <Map<String, Object?>>[];
  for (final file in files) {
    final bytes = await file.readAsBytes();
    read.add({
      'name': file.name,
      'type': file.mimeType,
      'size': file.size,
      'path': file.path,
      'text': utf8.decode(bytes, allowMalformed: true),
    });
  }
  heard.add({'area': area, 'view': view, 'files': read});
}

/// The panel of one view in files mode.
Widget filesPanel(BuildContext context, VoidCallback open) {
  final id = View.of(context).viewId;
  final view = filesViews.putIfAbsent(id, FilesView.new);
  Widget label(String text) => Text(text, style: _style);
  Widget box(
    String name, {
    double height = 56,
    Color color = const Color(0xFFCCDDEE),
  }) => SizedBox(
    key: view.key(name),
    height: height,
    child: ColoredBox(
      color: color,
      child: Center(child: label(name)),
    ),
  );
  Widget area(String name, {double height = 56}) => FileDropArea(
    onFiles: (files) => unawaited(_record(name, context, files)),
    builder: (context, over, child) {
      view.over[name] = over;
      return over
          ? ColoredBox(color: const Color(0xFFFFEECC), child: child)
          : child;
    },
    child: box(name, height: height),
  );
  Widget button(String name, VoidCallback onTap) => GestureDetector(
    key: view.key(name),
    onTap: onTap,
    child: Container(
      padding: const EdgeInsets.all(6),
      color: const Color(0xFFDDDDDD),
      child: label(name),
    ),
  );
  Widget field(
    String name,
    TextEditingController controller,
    FocusNode focus,
  ) => GestureDetector(
    key: view.key(name),
    behavior: HitTestBehavior.opaque,
    onTap: focus.requestFocus,
    child: Container(
      padding: const EdgeInsets.all(6),
      decoration: BoxDecoration(
        border: Border.all(color: const Color(0xFF204060)),
      ),
      child: EditableText(
        controller: controller,
        focusNode: focus,
        style: _style,
        cursorColor: const Color(0xFF204060),
        backgroundCursorColor: const Color(0xFFCCCCCC),
        selectionControls: emptyTextSelectionControls,
      ),
    ),
  );
  void call(String name, Future<Object?> Function() run) {
    final started = DateTime.now();
    unawaited(
      run().then(
        (value) => calls.add({
          'name': name,
          'view': id,
          'result': '$value',
          'ms': DateTime.now().difference(started).inMilliseconds,
        }),
        onError: (Object error) => calls.add({
          'name': name,
          'view': id,
          'error': _errorName(error),
          'ms': DateTime.now().difference(started).inMilliseconds,
        }),
      ),
    );
  }

  Future<Object?> picked(Future<PickAnswer> answer) async {
    final result = await answer;
    return switch (result) {
      PickedFiles(:final files) =>
        'picked ${[for (final file in files) '${file.name}:${file.size}:${file.mimeType}'].join(',')}',
      PickCancelled() => 'cancelled',
      PickRefused() => 'refused',
    };
  }

  // What clipboardFiles gave: each file's name, size and type, or `none`.
  Future<Object?> clipped(Future<List<WindowFile>> answer) async {
    final files = await answer;
    return files.isEmpty
        ? 'none'
        : 'files ${[for (final file in files) '${file.name}:${file.size}:${file.mimeType}'].join(',')}';
  }

  final landing = Uri.base.resolve('landing.html?from=link');
  // The same calls with no click behind them, started from the test's own script.
  noClick[id] = (name) {
    switch (name) {
      case 'pick':
        call('nc_pick', () => picked(pickFiles(context)));
      case 'clip':
        call('nc_clip', () => clipped(clipboardFiles(context)));
      case 'link':
        call('nc_link', () async => await openLink(context, landing));
      case 'when':
        final completer = _when = Completer<Uri>();
        call('nc_when', () => openLinkWhen(context, completer.future));
    }
  };
  final mover = KeyedSubtree(
    key: _moverKey,
    child: FileDropArea(
      onFiles: (files) => unawaited(_record('mover', context, files)),
      builder: (context, over, child) {
        view.over['mover'] = over;
        return child;
      },
      child: FilePasteArea(
        onFiles: (files) => unawaited(_record('mover_paste', context, files)),
        child: Builder(
          builder: (context) => Column(
            children: [
              box('mover', color: const Color(0xFFDDEECC)),
              field(
                'moverField',
                filesViews[View.of(context).viewId]!.innerField,
                filesViews[View.of(context).viewId]!.innerFocus,
              ),
            ],
          ),
        ),
      ),
    ),
  );
  return ColoredBox(
    color: const Color(0xFFFFFFFF),
    child: SingleChildScrollView(
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            const _EventProbe(),
            label('view $id'),
            Wrap(
              spacing: 6,
              runSpacing: 6,
              children: [
                button('open', open),
                button('dialog', () {
                  unawaited(
                    showGeneralDialog<void>(
                      context: context,
                      barrierDismissible: true,
                      barrierLabel: 'close',
                      barrierColor: const Color(0x66000000),
                      pageBuilder: (dialogContext, _, _) => Center(
                        child: GestureDetector(
                          onTap: () => Navigator.of(dialogContext).pop(),
                          child: Container(
                            width: 5000,
                            height: 5000,
                            color: const Color(0xFFEEEEEE),
                            child: Center(
                              child: label('dialog (tap to close)'),
                            ),
                          ),
                        ),
                      ),
                    ),
                  );
                }),
                button('move', () => moverView.value = id),
                button(
                  'clip',
                  () => call('clip', () => clipped(clipboardFiles(context))),
                ),
                button(
                  'clip_text',
                  () => call(
                    'clip_text',
                    () => clipped(clipboardFiles(context, alsoWithText: true)),
                  ),
                ),
                button(
                  'text',
                  () => call('text', () async {
                    final answer = await clipboardText(
                      context,
                      timeout: const Duration(seconds: 1),
                    );
                    return switch (answer) {
                      PastedText(:final text) => 'text $text',
                      PasteRefused() => 'refused',
                      PasteUnanswered() => 'unanswered',
                    };
                  }),
                ),
                button(
                  'copy',
                  () => call('copy', () => copyText(context, 'words of $id')),
                ),
                button(
                  'pick_one',
                  () => call(
                    'pick_one',
                    () => picked(pickFiles(context, multiple: false)),
                  ),
                ),
                button(
                  'pick_many',
                  () => call('pick_many', () => picked(pickFiles(context))),
                ),
                button(
                  'pick_image',
                  () => call(
                    'pick_image',
                    () => picked(pickFiles(context, accept: const ['image/*'])),
                  ),
                ),
                button(
                  'pick_late',
                  () => call('pick_late', () async {
                    await Future<void>.delayed(Duration(milliseconds: lateMs));
                    // ignore: use_build_context_synchronously
                    return picked(pickFiles(context));
                  }),
                ),
                button(
                  'link',
                  () => call(
                    'link',
                    () async => await openLink(context, landing),
                  ),
                ),
                button(
                  'link_mail',
                  () => call(
                    'link_mail',
                    () async => await openLink(
                      context,
                      Uri.parse('mailto:someone@example.test'),
                    ),
                  ),
                ),
                button(
                  'link_bad',
                  () => call(
                    'link_bad',
                    () async => await openLink(
                      context,
                      Uri.parse('javascript:alert(1)'),
                    ),
                  ),
                ),
                button(
                  'link_late',
                  () => call('link_late', () async {
                    await Future<void>.delayed(Duration(milliseconds: lateMs));
                    // ignore: use_build_context_synchronously
                    return openLink(context, landing);
                  }),
                ),
                button('when', () {
                  final completer = _when = Completer<Uri>();
                  call('when', () => openLinkWhen(context, completer.future));
                }),
                button('when_bad', () {
                  final completer = _when = Completer<Uri>();
                  call(
                    'when_bad',
                    () => openLinkWhen(context, completer.future),
                  );
                }),
                button(
                  'save',
                  () => call('save', () async {
                    final answer = await saveFile(
                      context,
                      name: 'caney saved.txt',
                      bytes: Uint8List.fromList(
                        utf8.encode('saved from view $id\nline 2'),
                      ),
                      mimeType: 'text/plain',
                    );
                    return switch (answer) {
                      Saved(:final path) => 'saved ${path ?? 'null'}',
                      SaveCancelled() => 'cancelled',
                      SaveRefused() => 'refused',
                    };
                  }),
                ),
              ],
            ),
            const SizedBox(height: 8),
            area('drop'),
            const SizedBox(height: 8),
            SizedBox(
              height: 56,
              child: IndexedStack(children: [area('tabA'), area('tabB')]),
            ),
            const SizedBox(height: 8),
            SizedBox(
              key: view.key('scroller'),
              height: 70,
              child: SingleChildScrollView(
                child: Column(
                  children: [const SizedBox(height: 200), area('far')],
                ),
              ),
            ),
            const SizedBox(height: 8),
            ValueListenableBuilder<bool>(
              valueListenable: alsoWithText,
              builder: (context, also, _) => FilePasteArea(
                alsoWithText: also,
                onFiles: (files) => unawaited(_record('paste', context, files)),
                child: field('pasteField', view.pasteField, view.pasteFocus),
              ),
            ),
            const SizedBox(height: 8),
            field('plainField', view.plainField, view.plainFocus),
            const SizedBox(height: 8),
            ValueListenableBuilder<int?>(
              valueListenable: moverView,
              builder: (context, at, _) =>
                  at == id ? mover : const SizedBox.shrink(),
            ),
          ],
        ),
      ),
    ),
  );
}

/// What each drag and paste event looked like once it had gone through every listener: whether it was cancelled, and the drop effect
/// the page left on it. A browser opens a file dropped where the event is not cancelled.
final dragLog = <Map<String, Object?>>[];

final class _EventProbe extends StatefulWidget {
  const _EventProbe();

  @override
  State<_EventProbe> createState() => _EventProbeState();
}

final class _EventProbeState extends State<_EventProbe> {
  web.Window? _window;
  final _functions = <String, JSFunction>{};

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_window != null) return;
    final document = viewDocument(context) as web.Document?;
    final window = document?.defaultView;
    if (window == null) return;
    _window = window;
    final view = View.of(context).viewId;
    for (final type in const ['dragenter', 'dragover', 'drop', 'paste']) {
      final listener = ((web.Event event) {
        final drag = type != 'paste';
        final transfer = drag
            ? (event as web.DragEvent).dataTransfer
            : (event as web.ClipboardEvent).clipboardData;
        dragLog.add({
          'type': type,
          'view': view,
          'cancelled': event.defaultPrevented,
          'effect': drag
              ? (event as web.DragEvent).dataTransfer?.dropEffect
              : null,
          'files': transfer?.files.length,
          'trusted': event.isTrusted,
        });
        if (dragLog.length > 200) dragLog.removeAt(0);
      }).toJS;
      _functions[type] = listener;
      window.addEventListener(type, listener);
    }
  }

  @override
  void dispose() {
    for (final entry in _functions.entries) {
      _window?.removeEventListener(entry.key, entry.value);
    }
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => const SizedBox.shrink();
}

// A release build renames types, so the names the test reads are given here.
String _errorName(Object error) => switch (error) {
  ArgumentError() => 'ArgumentError',
  StateError() => 'StateError',
  UnsupportedError() => 'UnsupportedError',
  _ => 'other',
};
