import 'package:caney/shell.dart' show ResizeDivider, ShellWords;
import 'package:material_ui/material_ui.dart';

import 'canoa_layout.dart';

/// The bottom panel's frame: a divider that resizes it, and [child] (a work panel) in the height [layout] holds. It is drawn only
/// while a surface offers the bottom slot, so a window with none has no empty panel.
class BottomPanel extends StatelessWidget {
  const BottomPanel({super.key, required this.layout, required this.height, required this.maxHeight, required this.child});

  final CanoaLayout layout;

  /// The height to draw, within what the window allows.
  final double height;

  /// The most the window allows, which a drag is held to.
  final double maxHeight;
  final Widget child;

  double _held(double value) => value.clamp(CanoaLayout.bottomMin, maxHeight < CanoaLayout.bottomMin ? CanoaLayout.bottomMin : maxHeight);

  @override
  Widget build(BuildContext context) => SizedBox(
    height: height,
    child: Column(children: [
      ResizeDivider(
        key: const ValueKey('divider Resize the bottom panel'),
        axis: Axis.vertical,
        label: 'Resize the bottom panel',
        value: ShellWords.of(context).pixels(height.round()),
        growsTowardEnd: false,
        onDelta: (delta) => layout.setPanelSize(PanelSlot.bottom, _held(_held(layout.panelExtent(PanelSlot.bottom)) - delta)),
        onEnd: () => layout.setPanelSize(PanelSlot.bottom, _held(layout.panelExtent(PanelSlot.bottom)), keep: true),
        onReset: () => layout.setPanelSize(PanelSlot.bottom, null),
      ),
      Expanded(child: child),
    ]),
  );
}
