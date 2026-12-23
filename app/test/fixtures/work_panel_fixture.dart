import 'package:canoa/session_store.dart';
import 'package:canoa/shell/canoa_layout.dart';
import 'package:canoa/shell/surface.dart';
import 'package:canoa/shell/work_panel.dart';
import 'package:material_ui/material_ui.dart';

/// A panel of surfaces as the frame draws one, its bar over its body, for a test that needs no frame around it.
Widget workPanel({
  required SurfaceSlot slot,
  required ChatSession session,
  required SessionSurfaces surfaces,
  required List<WorkSurface> offered,
  required CanoaLayout layout,
}) => Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
  WorkPanelBar(slot: slot, session: session, surfaces: surfaces, offered: offered, layout: layout),
  const Divider(height: 1),
  Expanded(child: WorkPanelBody(slot: slot, session: session, surfaces: surfaces, offered: offered)),
]);
