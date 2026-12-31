import 'dart:async';

import 'package:caney/appearance.dart';
import 'package:caney/shell.dart';
import 'package:material_ui/material_ui.dart';

import 'devices.dart';
import 'play_elsewhere.dart';

IconData shapeIcon(PlayDeviceShape shape) => switch (shape) {
  PlayDeviceShape.television => Icons.tv,
  PlayDeviceShape.speaker => Icons.speaker,
  PlayDeviceShape.screen => Icons.monitor,
  PlayDeviceShape.group => Icons.speaker_group_outlined,
  PlayDeviceShape.other => Icons.devices_other,
};

/// "Play here" and "Stop there" for what is on a device, or "Close" where there is nothing of ours to stop.
class HereOrThere<T extends Object> extends StatelessWidget {
  const HereOrThere({
    super.key,
    required this.elsewhere,
    required this.page,
    this.before,
    this.more = const [],
    this.alignment = MainAxisAlignment.start,
    this.first = false,
  });

  final PlayElsewhere<T> elsewhere;

  /// The item of the page these stand on: "Play here" on another's opens its page.
  final T page;

  /// Runs in the press, ahead of what the button does.
  final VoidCallback? before;
  final List<Widget> more;
  final MainAxisAlignment alignment;

  /// A remote begins at "Play here".
  final bool first;

  @override
  Widget build(BuildContext context) {
    final on = elsewhere.current;
    if (on == null) return const SizedBox.shrink();
    final words = AppWords.of(context);
    final playHere = FilledButton(
      onPressed: elsewhere.moving
          ? null
          : () {
              before?.call();
              if (on.item != page) elsewhere.onOpen(on.item);
              unawaited(elsewhere.playHere());
            },
      child: Text(words('elsewhere.playHere')),
    );

    return OverflowBar(
      alignment: alignment,
      overflowAlignment: OverflowBarAlignment.center,
      spacing: 8,
      overflowSpacing: 4,
      children: [
        ...more,
        first ? FirstFocus.here(child: playHere) : playHere,
        TextButton(
          onPressed: elsewhere.moving
              ? null
              : () {
                  before?.call();
                  unawaited(elsewhere.stopThere());
                },
          child: Text(
            words(stoppable(on) ? 'elsewhere.stopThere' : 'elsewhere.close'),
          ),
        ),
      ],
    );
  }
}
