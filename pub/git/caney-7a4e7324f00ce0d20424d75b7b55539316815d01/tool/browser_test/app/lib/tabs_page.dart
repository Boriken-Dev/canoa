// The page `tool/browser_test/tabs.mjs` drives (the test app opened with `?tabs`): a `TabStrip` whose menu opens a window, an `AppLink` with
// the address of a route, and a `MenuArea` with a row and text in it. What they did, and where each text is, is read back through `window.probeTabs()`.
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:caney/caney.dart';
import 'package:material_ui/material_ui.dart';

final tabsMode = Uri.base.queryParameters.containsKey('tabs');

final _did = <String>[];

Widget tabsPage() {
  globalContext['probeTabs'] = (() => _state().toJS).toJS;
  return MaterialApp(
    debugShowCheckedModeBanner: false,
    theme: ThemeData(colorSchemeSeed: Colors.teal),
    home: const Material(child: _Page()),
  );
}

class _Page extends StatefulWidget {
  const _Page();

  @override
  State<_Page> createState() => _PageState();
}

class _PageState extends State<_Page> {
  List<String> _tabs = ['one', 'two', 'three', 'four'];
  String _selected = 'one';

  void _window(String what) {
    final opened = AppWindows.of(context).open(
      WindowRequest(
        kind: 'tab',
        title: what,
        size: const Size(300, 200),
        builder: (_) => const SizedBox(),
      ),
    );
    _did.add(opened == null ? 'refused' : 'window $what');
  }

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      TabStrip(
        label: 'Tabs',
        tabs: [
          for (final id in _tabs)
            ShellTab(id: id, label: 'Tab $id', icon: Icons.terminal),
        ],
        selected: _selected,
        onSelect: (id) => setState(() => _selected = id),
        onClose: (id) => setState(() => _tabs = [..._tabs]..remove(id)),
        onMove: (id, index) => setState(
          () => _tabs = [..._tabs]
            ..remove(id)
            ..insert(index, id),
        ),
        menu: (id) => [
          ShellMenuItem(label: 'To a window', onPressed: () => _window(id)),
        ],
      ),
      const SizedBox(height: 200),
      Padding(
        padding: const EdgeInsets.all(16),
        child: AppLink(
          address: pageLink('/run/3'),
          onOpen: () => _did.add('open'),
          child: const Padding(
            padding: EdgeInsets.all(16),
            child: Text('Run 3'),
          ),
        ),
      ),
      MenuArea(
        items: () => [
          ShellMenuItem(label: 'Stop', onPressed: () => _did.add('stop')),
        ],
        child: Column(
          children: [
            SideRow(title: 'Host 7', onTap: () => _did.add('host')),
            const SelectionArea(child: Text('a note to select')),
          ],
        ),
      ),
      const Text('nothing here'),
    ],
  );
}

String _state() {
  final texts = <String, Object?>{};
  void visit(Element element) {
    if (element.widget case final Text text) {
      final box = element.findRenderObject();
      if (box is RenderBox && box.attached && box.hasSize) {
        final at = box.localToGlobal(Offset.zero);
        if (at.isFinite) {
          texts[text.data ?? ''] = {
            'x': at.dx,
            'y': at.dy,
            'w': box.size.width,
            'h': box.size.height,
          };
        }
      }
    }
    element.visitChildren(visit);
  }

  WidgetsBinding.instance.rootElement?.visitChildren(visit);
  return jsonEncode({
    'did': _did,
    'texts': texts,
    'link': '${pageLink('/run/3')}',
  });
}
