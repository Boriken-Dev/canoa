// The page `tool/browser_test/copy.mjs` drives (the test app opened with `?copy`): a frame with words, a button, a row, a field and a
// menu in its section, words in a panel that goes out to a window, and a dialog. What was pressed, and where each text is in which
// view, is read back through `window.probeCopy()`.
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:caney/caney.dart';
import 'package:material_ui/material_ui.dart';

final copyMode = Uri.base.queryParameters.containsKey('copy');

final _layout = ShellLayout()..setPanelOpen(PanelSlot.right, true);
final _field = TextEditingController();
final _fieldFocus = FocusNode();
var _pressed = 0, _row = 0;

Widget copyPage() {
  globalContext['probeCopy'] = (() => _state().toJS).toJS;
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
          main: (_) => const _Main(),
        ),
      ],
      right: ShellPanel(
        title: 'Notes',
        windowTitle: 'caney copy panel',
        windowSize: const Size(480, 400),
        body: (_) => const Align(
          alignment: Alignment.topLeft,
          child: Padding(
            padding: EdgeInsets.all(16),
            child: Text('panel words here'),
          ),
        ),
      ),
    ),
  );
}

class _Main extends StatelessWidget {
  const _Main();

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.all(16),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: 12,
      children: [
        const Text('alpha words here'),
        const Text('bravo words here'),
        TextButton(onPressed: () => _pressed++, child: const Text('Press me')),
        InkWell(
          onTap: () => _row++,
          child: const Padding(
            padding: EdgeInsets.symmetric(vertical: 8),
            child: Text('a row to press'),
          ),
        ),
        SizedBox(
          width: 300,
          child: TextField(controller: _field, focusNode: _fieldFocus),
        ),
        FilledButton(
          onPressed: () => showShellDialog<void>(
            context,
            builder: (_) => const ShellDialog(
              title: 'A dialog',
              body: Text('dialog words here'),
            ),
          ),
          child: const Text('Open dialog'),
        ),
        FilledButton(
          // In the click itself: a browser opens a window for that alone.
          onPressed: () => ShellFrame.of(context).openWindow(PanelSlot.right),
          child: const Text('Open window'),
        ),
        MenuArea(
          items: () => [ShellMenuItem(label: 'Rename', onPressed: () {})],
          child: const Text('menu words here'),
        ),
      ],
    ),
  );
}

String _state() {
  final texts = <String, List<Object>>{};
  Object? field;
  void visit(Element element) {
    final widget = element.widget;
    if (widget is Text || widget is TextField) {
      final box = element.findRenderObject();
      if (box is RenderBox && box.attached && box.hasSize) {
        final at = box.localToGlobal(Offset.zero);
        final rect = {
          'x': at.dx,
          'y': at.dy,
          'w': box.size.width,
          'h': box.size.height,
          'view': View.of(element).viewId,
        };
        if (widget is Text) {
          (texts[widget.data ?? ''] ??= []).add(rect);
        } else {
          field = rect;
        }
      }
    }
    element.visitChildren(visit);
  }

  WidgetsBinding.instance.rootElement!.visitChildren(visit);
  return jsonEncode({
    'texts': texts,
    'field': field,
    'pressed': _pressed,
    'row': _row,
    'typed': _field.text,
    'caret': _field.selection.baseOffset,
    'focus': _fieldFocus.hasPrimaryFocus,
  });
}
