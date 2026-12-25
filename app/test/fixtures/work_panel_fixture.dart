import 'package:caney/shell.dart' show ToolMenu;
import 'package:canoa/session_store.dart';
import 'package:canoa/shell/canoa_layout.dart';
import 'package:canoa/shell/surface.dart';
import 'package:canoa/shell/work_panel.dart';
import 'package:flutter/gestures.dart' show PointerDeviceKind;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

/// A panel of surfaces as the frame draws one, its bar over its body, for a test that needs no frame around it. The bar ends in the
/// panel's menu (`panel-more`) the way the frame's buttons do.
Widget workPanel({
  required SurfaceSlot slot,
  required ChatSession session,
  required SessionSurfaces surfaces,
  required List<WorkSurface> offered,
  CanoaLayout? layout,
}) {
  final moved = layout ?? CanoaLayout();
  return Material(child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
    WorkPanelBar(
      slot: slot,
      session: session,
      surfaces: surfaces,
      offered: offered,
      controls: Builder(
        builder: (context) => ToolMenu(
          key: const ValueKey('panel-more'),
          icon: Icons.more_horiz,
          tooltip: 'Panel menu',
          items: () => workPanelMenu(context, slot: slot, session: session, surfaces: surfaces, layout: moved),
        ),
      ),
    ),
    const Divider(height: 1),
    Expanded(child: WorkPanelBody(slot: slot, session: session, surfaces: surfaces, offered: offered)),
  ]));
}

/// The tab the strip knows by [id] (a surface's id, or `surface:tab` for one of its own tabs).
Finder stripTab(String id) => find.byKey(ValueKey(id));

/// The close button of the tab [id], which the selected tab has.
Finder stripClose(String id) => find.descendant(of: stripTab(id), matching: find.byIcon(Icons.close)).first;

/// The + button of a strip, and the menu button of a panel in a frame.
Finder get stripAdd => find.byTooltip('New tab');
Finder get frameMenu => find.byIcon(Icons.more_horiz);

/// Opens the + menu and chooses the entry [label].
Future<void> chooseNew(WidgetTester tester, String label) async {
  await tester.tap(stripAdd);
  await tester.pumpAndSettle();
  await tester.tap(find.text(label));
  await tester.pumpAndSettle();
}

/// Presses the close button of the tab [id], which a tab that is not the selected one shows while the pointer is over it.
Future<void> closeByHover(WidgetTester tester, String id) async {
  final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
  await mouse.addPointer(location: tester.getCenter(stripTab(id)));
  addTearDown(mouse.removePointer);
  await mouse.moveTo(tester.getCenter(stripTab(id)));
  await tester.pumpAndSettle();
  await tester.tap(stripClose(id));
}
