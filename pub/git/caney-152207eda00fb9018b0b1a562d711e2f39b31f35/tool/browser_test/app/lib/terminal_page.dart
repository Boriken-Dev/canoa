// The page `tool/browser_test/terminal.mjs` drives (the test app opened with `?terminal`), a library loaded late: a terminal in the page
// and one in the window the "open" button opens, each with a program that only notes what it is sent. `window.probeTerminals()` gives, for
// each view, what was typed and where its texts are; `window.terminalPrint(view, text)` prints, and `window.terminalSet(view, what)`
// changes a terminal.
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:caney/caney.dart';
import 'package:caney/terminal.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

final _faces = <int, _FaceState>{};

Widget terminalPage() {
  globalContext['probeTerminals'] = (() => jsonEncode({
    for (final MapEntry(:key, :value) in _faces.entries) '$key': value.state(),
  }).toJS).toJS;
  globalContext['terminalPrint'] = ((int view, String text) {
    _faces[view]!.screen.add(utf8.encode(text));
  }).toJS;
  globalContext['terminalSet'] = ((int view, String what) {
    final face = _faces[view]!;
    switch (what) {
      case 'watch':
        face.screen.takesInput = false;
      case 'take':
        face.screen.takesInput = true;
      case 'all':
        face.screen.selectAll();
      case 'fresh':
        face.typed = '';
    }
  }).toJS;
  return const _Face();
}

class _Face extends StatefulWidget {
  const _Face();

  @override
  State<_Face> createState() => _FaceState();
}

class _FaceState extends State<_Face> {
  late final screen = TerminalScreen(
    onInput: (bytes) => typed += utf8.decode(bytes),
    onSize: (columns, rows) => size = [columns, rows],
  );
  final node = FocusNode();
  final box = GlobalKey();
  String typed = '';
  List<int> size = const [];
  int palette = 0;
  double fontSize = 13;
  int? _view;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _faces[_view = View.of(context).viewId] = this;
  }

  @override
  void dispose() {
    _faces.remove(_view);
    node.dispose();
    screen.dispose();
    super.dispose();
  }

  Map<String, Object?> state() {
    final texts = <String, Object?>{};
    Object? rectOf(RenderObject? box) {
      if (box is! RenderBox || !box.attached || !box.hasSize) return null;
      final at = box.localToGlobal(Offset.zero);
      return {
        'x': at.dx,
        'y': at.dy,
        'w': box.size.width,
        'h': box.size.height,
      };
    }

    void visit(Element element) {
      if (element.widget case Text(:final data?)) {
        texts[data] = rectOf(element.findRenderObject());
      }
      element.visitChildren(visit);
    }

    context.visitChildElements(visit);
    return {
      'typed': typed,
      'size': size,
      'palette': palette,
      'fontSize': fontSize,
      'focused': node.hasPrimaryFocus,
      'selection': screen.selection,
      'text': screen.text(),
      'texts': texts,
      'box': rectOf(box.currentContext?.findRenderObject()),
    };
  }

  @override
  Widget build(BuildContext context) => MaterialApp(
    debugShowCheckedModeBanner: false,
    theme: ThemeData(colorSchemeSeed: Colors.teal),
    home: Material(
      child: CallbackShortcuts(
        bindings: {
          const SingleActivator(LogicalKeyboardKey.keyK, control: true): () =>
              palette++,
        },
        child: Column(
          children: [
            Row(
              children: [
                Builder(
                  builder: (context) => TextButton(
                    onPressed: () => AppWindows.of(context).open(
                      WindowRequest(
                        kind: 'terminal',
                        title: 'caney terminal window',
                        size: const Size(700, 500),
                        builder: (_) => const _Face(),
                      ),
                    ),
                    child: const Text('open'),
                  ),
                ),
                TextButton(onPressed: () {}, child: const Text('other')),
              ],
            ),
            Expanded(
              child: TerminalScreenView(
                screen,
                key: box,
                label: 'Test shell',
                focusNode: node,
                fontSize: fontSize,
                onFontSize: (size) => setState(() => fontSize = size),
                leaves: (event) =>
                    event.logicalKey == LogicalKeyboardKey.keyK &&
                    HardwareKeyboard.instance.isControlPressed,
              ),
            ),
          ],
        ),
      ),
    ),
  );
}
