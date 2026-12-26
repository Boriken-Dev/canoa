// The page `tool/browser_test/item_table.mjs` drives (the test app opened with `?table`): an `ItemTable` whose rows open a tab from the
// middle button, a `SegmentedChoice` and a `CommandLine`. What they did, and where each text is, is read back through `window.probeTable()`.
import 'dart:async';
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:caney/caney.dart';
import 'package:material_ui/material_ui.dart';

final tableMode = Uri.base.queryParameters.containsKey('table');

/// With `&rows=100000`: as many, each of one height out of several.
final _many = int.tryParse(Uri.base.queryParameters['rows'] ?? '');

final _did = <String, Object?>{
  'opened': <String>[],
  'asked': <String>[],
  'built': 0,
};

Widget tablePage() {
  globalContext['probeTable'] = (() => _state().toJS).toJS;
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
  String _show = 'all';
  Set<String> _selected = {};
  ItemSort _sort = (column: 'name', ascending: true);
  late final _rows = [for (var i = 0; i < (_many ?? 60); i++) i];

  @override
  Widget build(BuildContext context) {
    _did['show'] = _show;
    _did['selected'] = [..._selected];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        SegmentedChoice<String>(
          label: 'Show',
          selected: _show,
          onChanged: (value) => setState(() => _show = value),
          options: const [
            SegmentOption(value: 'all', label: 'All'),
            SegmentOption(value: 'open', label: 'Open'),
          ],
        ),
        const SizedBox(width: 400, child: CommandLine('caney table --all')),
        Expanded(
          child: ItemTable<int>(
            cardsBelow: 0,
            rows: _sort.ascending ? _rows : [..._rows.reversed],
            rowId: (row) => '$row',
            rowName: (row) => 'Row $row',
            sort: _sort,
            onSort: (column) => setState(() {
              (_did['asked']! as List).add(column);
              _sort = (column: column, ascending: !_sort.ascending);
            }),
            below: _many == null
                ? null
                : (_, row) => row % 3 == 0
                      ? SizedBox(height: 20.0 + row % 7 * 9)
                      : null,
            onOpen: (row) => (_did['opened']! as List).add('$row'),
            onOpenAside: (row) => unawaited(
              openLink(context, Uri.base.replace(path: '/aside-$row')),
            ),
            menu: (row) => [
              ShellMenuItem(
                label: 'Stop $row',
                onPressed: () => _did['stopped'] = row,
              ),
            ],
            selected: _selected,
            onSelected: (now) => setState(() => _selected = now),
            columns: [
              ItemColumn(
                id: 'name',
                label: 'Name',
                sortable: true,
                cell: (_, row) {
                  _did['built'] = (_did['built']! as int) + 1;
                  return Text('name $row');
                },
              ),
              ItemColumn(
                id: 'cost',
                label: 'Cost',
                cell: (_, row) => Text('cost $row'),
              ),
            ],
          ),
        ),
      ],
    );
  }
}

String _state() {
  final texts = <String, Object?>{};
  Object? copy, list;
  var copied = false;
  void visit(Element element) {
    final widget = element.widget;
    final box =
        widget is Text || widget is IconButton || widget is CustomScrollView
        ? element.findRenderObject()
        : null;
    final at = box is RenderBox && box.attached && box.hasSize
        ? box.localToGlobal(Offset.zero)
        : null;
    // A row kept alive outside of the list is nowhere.
    if (box is RenderBox && at != null && at.isFinite) {
      final rect = {
        'x': at.dx,
        'y': at.dy,
        'w': box.size.width,
        'h': box.size.height,
      };
      if (widget is Text) texts[widget.data ?? ''] = rect;
      if (widget is IconButton) copy = rect;
      if (widget is CustomScrollView) list = rect;
    }
    if (widget is Icon && widget.icon == Icons.check) copied = true;
    element.visitChildren(visit);
  }

  WidgetsBinding.instance.rootElement?.visitChildren(visit);
  return jsonEncode({
    ..._did,
    'texts': texts,
    'copy': copy,
    'list': list,
    'copied': copied,
  });
}
