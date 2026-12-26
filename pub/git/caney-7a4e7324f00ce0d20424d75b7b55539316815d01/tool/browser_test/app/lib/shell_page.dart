// The page `tool/browser_test/shell_frame.mjs` drives (the test app opened with `?shell`): a small `ShellFrame` with a right panel
// whose header sends it out to a window of its own and back. The panel's field, the frame's buttons and the panel's placement are
// read back through `window.probeShell()`.
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:caney/caney.dart';
import 'package:material_ui/material_ui.dart';

final shellMode = Uri.base.queryParameters.containsKey('shell');

final _layout = ShellLayout()..setPanelOpen(PanelSlot.right, true);

/// A context below the frame, to ask it what it does.
BuildContext? _inFrame;

/// The panel's field in each view it is drawn in, by view id.
final _fields =
    <int, ({TextEditingController text, FocusNode focus, GlobalKey key})>{};

/// The page's app: a frame of two sections and a right panel that holds a field.
Widget shellPage() {
  globalContext['probeShell'] = (() => _state().toJS).toJS;
  return MaterialApp(
    debugShowCheckedModeBanner: false,
    theme: ThemeData(colorSchemeSeed: Colors.teal),
    home: ShellFrame(
      layout: _layout,
      // One form at every width, so that the panel lies beside the main view however large the browser's window is.
      breakpoints: const ShellBreakpoints(phone: 0, compact: 0, wide: 0),
      sections: [
        AppSection(
          id: 'home',
          label: 'Home',
          icon: Icons.home_outlined,
          main: (context) {
            _inFrame = context;
            return Center(
              child: TextButton(
                onPressed: () => showShellDialog<void>(
                  context,
                  builder: (_) => const ShellDialog(
                    title: 'Add a notifier',
                    body: Text('Where it is sent'),
                  ),
                ),
                child: const Text('Add'),
              ),
            );
          },
        ),
        AppSection(
          id: 'runs',
          label: 'Runs',
          icon: Icons.play_circle_outline,
          main: (_) => const Center(child: Text('Runs')),
        ),
      ],
      right: ShellPanel(
        title: 'Notes',
        windowTitle: 'caney shell panel',
        windowSize: const Size(480, 400),
        body: (_) => const _Field(),
      ),
    ),
  );
}

class _Field extends StatefulWidget {
  const _Field();

  @override
  State<_Field> createState() => _FieldState();
}

class _FieldState extends State<_Field> {
  final _text = TextEditingController();
  final _focus = FocusNode();
  final _key = GlobalKey();
  int? _view;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final view = View.of(context).viewId;
    if (_view != view) {
      if (_view != null) _fields.remove(_view);
      _view = view;
      _fields[view] = (text: _text, focus: _focus, key: _key);
    }
  }

  @override
  void dispose() {
    if (_fields[_view]?.text == _text) _fields.remove(_view);
    _text.dispose();
    _focus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.all(12),
    child: Align(
      alignment: Alignment.topCenter,
      child: TextField(key: _key, controller: _text, focusNode: _focus),
    ),
  );
}

Map<String, Object?>? _rectOf(Element element) {
  final box = element.findRenderObject();
  if (box is! RenderBox || !box.attached || !box.hasSize) return null;
  final at = box.localToGlobal(Offset.zero);
  return {'x': at.dx, 'y': at.dy, 'w': box.size.width, 'h': box.size.height};
}

String _state() {
  final buttons = <Map<String, Object?>>[];
  void visit(Element element) {
    final widget = element.widget;
    // An entry of an open menu by its words.
    final said = switch (widget) {
      IconButton(:final tooltip) => tooltip,
      Text(:final data) => data,
      _ => null,
    };
    if (said != null) {
      buttons.add({
        'tooltip': said,
        'view': View.of(element).viewId,
        'rect': _rectOf(element),
      });
    }
    element.visitChildren(visit);
  }

  WidgetsBinding.instance.rootElement?.visitChildren(visit);
  final context = _inFrame;
  final frame = context != null && context.mounted
      ? ShellFrame.of(context)
      : null;
  return jsonEncode({
    'placement': frame?.placement(PanelSlot.right)?.name,
    'pinned': _layout.panelPlacement(PanelSlot.right)?.name,
    'open': _layout.panelOpen(PanelSlot.right),
    'words': {
      'menu': const ShellWords().panelMenu,
      'out': const ShellWords().panelWindow,
      'back': const ShellWords().panelBack,
    },
    'buttons': buttons,
    'fields': {
      for (final MapEntry(key: view, value: field) in _fields.entries)
        '$view': {
          'text': field.text.text,
          'focus': field.focus.hasFocus,
          'rect': switch (field.key.currentContext) {
            final Element element => _rectOf(element),
            _ => null,
          },
        },
    },
  });
}
