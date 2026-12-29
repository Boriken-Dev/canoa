// The page `tool/browser_test/item_tree.mjs` drives (the test app opened with `?tree`): an `ItemTree` with rows that are known, rows that
// are asked for, one that fails and one of 50,000. What was done, and where each text is, is read back through `window.probeTree()`.
import 'dart:async';
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:caney/caney.dart';
import 'package:flutter/scheduler.dart';
import 'package:material_ui/material_ui.dart';

final treeMode = Uri.base.queryParameters.containsKey('tree');

/// With `&open=200`: as many rows, open from the start, below a small folder. With `&endless`: children without an end.
final _open = int.tryParse(Uri.base.queryParameters['open'] ?? '');
final _endless = Uri.base.queryParameters.containsKey('endless');

final _chosen = <String>[], _opened = <String>[], _asked = <String>[];

/// How long each frame took the page's own code, in milliseconds.
final _frames = <double>[];
var _built = 0;
String? _dropped;

final _roots = _endless
    ? ['e']
    : _open != null
    ? ['few', 'numbers']
    : ['src/', 'lib/', 'broken/', 'numbers', 'readme'];
final _numbers = [for (var i = 0; i < (_open ?? 50000); i++) 'n$i'];

Widget treePage() {
  SchedulerBinding.instance.addTimingsCallback(
    (all) => _frames.addAll([
      for (final each in all) each.buildDuration.inMicroseconds / 1000,
    ]),
  );
  globalContext['probeTree'] = (() => _state().toJS).toJS;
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
  String _filter = '';

  Future<List<String>> _load(String folder) async {
    _asked.add(folder);
    await Future<void>.delayed(const Duration(milliseconds: 400));
    return switch (folder) {
      'src/' => ['main.dart', 'app.dart', 'parts/'],
      'lib/' => [],
      _ => throw StateError('no such folder'),
    };
  }

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      SizedBox(
        width: 300,
        child: TextField(
          decoration: const InputDecoration(labelText: 'Find'),
          onChanged: (value) => setState(() => _filter = value),
        ),
      ),
      Expanded(
        child: Row(
          children: [
            SizedBox(
              width: 400,
              child: ItemTree<String>(
                label: 'Files',
                roots: _roots,
                children: (item) => switch (item) {
                  _ when _endless => [item, '${item}0', '${item}1'],
                  _ when item.endsWith('/') => null,
                  'numbers' => _numbers,
                  'few' => const ['x1', 'x2'],
                  _ => const [],
                },
                startsOpen: (_) => _open != null || _endless,
                load: _load,
                itemId: (item) => item,
                name: (item) => item,
                filter: _filter,
                selected: _chosen.lastOrNull,
                onSelect: (item) => setState(() => _chosen.add(item)),
                onOpen: (item) => setState(() => _opened.add(item)),
                menu: (item) => [
                  ShellMenuItem(label: 'Remove $item', onPressed: () {}),
                ],
                drag: (item) => item.endsWith('/') ? null : item,
                row: (context, item) {
                  _built++;
                  return const TreeRow();
                },
              ),
            ),
            Expanded(
              child: DragTarget<String>(
                onAcceptWithDetails: (drop) =>
                    setState(() => _dropped = drop.data),
                builder: (context, _, _) =>
                    SizedBox.expand(child: Text('dropped $_dropped')),
              ),
            ),
          ],
        ),
      ),
    ],
  );
}

String _state() {
  final texts = <String, Object?>{}, arrows = <Object>[];
  Object? field;
  void visit(Element element) {
    final widget = element.widget;
    final box = widget is Text || widget is Icon || widget is TextField
        ? element.findRenderObject()
        : null;
    final at = box is RenderBox && box.attached && box.hasSize
        ? box.localToGlobal(Offset.zero)
        : null;
    if (box is RenderBox && at != null && at.isFinite) {
      final rect = {
        'x': at.dx,
        'y': at.dy,
        'w': box.size.width,
        'h': box.size.height,
      };
      if (widget is Text) texts[widget.data ?? ''] = rect;
      if (widget is TextField) field = rect;
      if (widget is Icon &&
          (widget.icon == Icons.chevron_right ||
              widget.icon == Icons.expand_more)) {
        arrows.add(rect);
      }
    }
    element.visitChildren(visit);
  }

  WidgetsBinding.instance.rootElement!.visitChildren(visit);
  return jsonEncode({
    'texts': texts,
    'arrows': arrows,
    'field': field,
    'chosen': _chosen,
    'opened': _opened,
    'frames': _frames,
    'asked': _asked,
    'built': _built,
  });
}
