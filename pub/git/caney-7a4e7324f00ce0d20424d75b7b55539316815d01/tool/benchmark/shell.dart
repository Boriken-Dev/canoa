// Counts what is built and times the frames of a shell with a long list: `flutter test tool/benchmark/shell.dart` prints a line for each
// thing done, and with CANEY_BENCHMARK=<file> writes them as JSON too. A frame here is build, layout and paint in a debug build, with no
// raster: a time says something only beside the same script's on the same machine at another commit. The counts are exact.
import 'dart:convert';
import 'dart:io';

import 'package:caney/caney.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

const _rows = 10000, _times = 60;

void main() {
  testWidgets('a shell with a list of $_rows rows', (tester) async {
    tester.view
      ..devicePixelRatio = 1
      ..physicalSize = const Size(1440, 900);
    addTearDown(tester.view.reset);

    var builds = 0;
    debugOnRebuildDirtyWidget = (_, _) => builds++;
    addTearDown(() => debugOnRebuildDirtyWidget = null);
    final results = <String, Map<String, num>>{};

    /// Does [step] [times] times, each followed by one frame.
    Future<void> measure(
      String name,
      Future<void> Function(int index) step, {
      int times = _times,
    }) async {
      final counts = <int>[], micros = <int>[];
      for (var i = 0; i < times; i++) {
        await step(i);
        builds = 0;
        final watch = Stopwatch()..start();
        await tester.pump(const Duration(milliseconds: 16));
        micros.add(watch.elapsedMicroseconds);
        counts.add(builds);
      }
      await tester.pumpAndSettle();
      counts.sort();
      micros.sort();
      results[name] = {
        'builds_median': counts[times ~/ 2],
        'builds_most': counts.last,
        'frame_ms_median': micros[times ~/ 2] / 1000,
        'frame_ms_p90': micros[times * 9 ~/ 10] / 1000,
      };
    }

    final layout = ShellLayout();
    final notices = ShellNotices();
    addTearDown(layout.dispose);
    addTearDown(notices.dispose);
    final app = _App(layout: layout, notices: notices);

    await measure('start', times: 5, (_) async {
      await tester.pumpWidget(const SizedBox());
      // The frame that is measured is the next one: this only gives it the app.
      tester.binding
        ..attachRootWidget(tester.binding.wrapWithDefaultView(app))
        ..scheduleFrame();
    });

    final list = tester.getCenter(find.byType(ItemTable<int>));
    final wheel = TestPointer(1, PointerDeviceKind.mouse)..hover(list);
    await measure(
      'scroll',
      (_) => tester.sendEventToBinding(wheel.scroll(const Offset(0, 100))),
    );

    await tester.tapAt(list);
    await tester.pumpAndSettle();
    await measure(
      'next row',
      (_) => tester.sendKeyEvent(LogicalKeyboardKey.arrowDown),
    );
    await measure(
      'last and first row',
      (index) => tester.sendKeyEvent(
        index.isEven ? LogicalKeyboardKey.end : LogicalKeyboardKey.home,
      ),
    );

    final rows = tester
        .state<ScrollableState>(
          find.descendant(
            of: find.byType(ItemTable<int>),
            matching: find.byType(Scrollable),
          ),
        )
        .position;
    await measure(
      'jump of the scroll bar',
      (index) async => rows.jumpTo(
        rows.maxScrollExtent * (index.isEven ? .5 : .25) + index * 1000,
      ),
    );

    final divider = await tester.startGesture(
      tester.getCenter(find.byKey(ShellFrame.sideDividerKey)),
      kind: PointerDeviceKind.mouse,
    );
    await measure(
      'drag of a divider',
      (index) => divider.moveBy(Offset(index < _times / 2 ? 3 : -3, 0)),
    );
    await divider.up();

    await measure(
      'other section',
      (index) async => layout.select(index.isEven ? 'other' : 'list'),
    );
    await measure(
      'panel opened and closed',
      (_) async => layout.togglePanel(PanelSlot.right),
    );
    await measure('notice', (index) async => notices.show('Notice $index'));
    await measure('resize', (index) async {
      tester.view.physicalSize = Size(1440.0 - index * 4, 900);
    });

    debugOnRebuildDirtyWidget = null;
    for (final MapEntry(key: name, value: result) in results.entries) {
      // ignore: avoid_print, the numbers are what this is run for
      print(
        '${name.padRight(24)} builds ${'${result['builds_median']}'.padLeft(5)} '
        '(most ${result['builds_most']}), frame ${result['frame_ms_median']} ms '
        '(p90 ${result['frame_ms_p90']})',
      );
    }
    if (Platform.environment['CANEY_BENCHMARK'] case final path?) {
      File(path).writeAsStringSync(
        '${const JsonEncoder.withIndent('  ').convert(results)}\n',
      );
    }
    await tester.pumpWidget(const SizedBox());
    await tester.pump(const Duration(minutes: 1));
  });
}

class _App extends StatelessWidget {
  const _App({required this.layout, required this.notices});

  final ShellLayout layout;
  final ShellNotices notices;

  @override
  Widget build(BuildContext context) => WindowsHost.wrap(
    MaterialApp(
      home: ShellFrame(
        layout: layout,
        notices: notices,
        topBar: const SizedBox(height: 40),
        right: ShellPanel(title: 'Details', body: (_) => const Text('Details')),
        sections: [
          AppSection(
            id: 'list',
            label: 'List',
            icon: Icons.list,
            side: (_) => SidePane(
              title: 'Groups',
              body: ListView.builder(
                itemCount: 200,
                itemBuilder: (_, index) => SideRow(
                  title: 'Group $index',
                  subtitle: 'Rows',
                  onTap: () {},
                ),
              ),
            ),
            main: (_) => const _Rows(),
          ),
          AppSection(
            id: 'other',
            label: 'Other',
            icon: Icons.circle_outlined,
            main: (_) => const Center(child: Text('Other')),
          ),
        ],
      ),
    ),
  );
}

class _Rows extends StatefulWidget {
  const _Rows();

  @override
  State<_Rows> createState() => _RowsState();
}

class _RowsState extends State<_Rows> {
  static final _all = [for (var i = 0; i < _rows; i++) i];
  Set<String> _selected = {};

  @override
  Widget build(BuildContext context) => ItemTable<int>(
    rows: _all,
    rowId: (row) => '$row',
    cardsBelow: 0,
    columns: [
      ItemColumn(id: 'name', label: 'Name', cell: (_, row) => Text('Row $row')),
      ItemColumn(
        id: 'size',
        label: 'Size',
        cell: (_, row) => Text('${row * 7}'),
      ),
      ItemColumn(
        id: 'note',
        label: 'Note',
        cell: (_, _) => const Text('A note'),
      ),
    ],
    selected: _selected,
    onSelected: (selected) => setState(() => _selected = selected),
  );
}
