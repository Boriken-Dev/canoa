import 'dart:async';

import 'package:caney/appearance.dart';
import 'package:caney/shell.dart';
import 'package:flutter/services.dart';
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
class HereOrThere<T extends Object> extends StatefulWidget {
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

  /// A remote begins at "Play here", and Up and Down come to it from outside.
  final bool first;

  @override
  State<HereOrThere<T>> createState() => _HereOrThereState<T>();
}

class _HereOrThereState<T extends Object> extends State<HereOrThere<T>> {
  static final _upAndDown = {
    LogicalKeyboardKey.arrowUp,
    LogicalKeyboardKey.arrowDown,
  };

  final _here = FocusNode();

  @override
  void dispose() {
    _here.dispose();
    super.dispose();
  }

  /// By where they lie an arrow from the end of a bar would come to "Stop there" first.
  void _entered(bool has) {
    if (has &&
        widget.first &&
        HardwareKeyboard.instance.logicalKeysPressed.any(_upAndDown.contains)) {
      _here.requestFocus();
    }
  }

  @override
  Widget build(BuildContext context) {
    final elsewhere = widget.elsewhere;
    final page = widget.page;
    final before = widget.before;
    final on = elsewhere.current;
    if (on == null) return const SizedBox.shrink();
    final words = AppWords.of(context);
    final playHere = FilledButton(
      focusNode: _here,
      onPressed: elsewhere.moving
          ? null
          : () {
              before?.call();
              if (on.item != page) elsewhere.onOpen(on.item);
              unawaited(elsewhere.playHere());
            },
      child: Text(words('elsewhere.playHere')),
    );

    return Focus(
      canRequestFocus: false,
      skipTraversal: true,
      includeSemantics: false,
      onFocusChange: _entered,
      child: OverflowBar(
        alignment: widget.alignment,
        overflowAlignment: OverflowBarAlignment.center,
        spacing: 8,
        overflowSpacing: 4,
        children: [
          ...widget.more,
          widget.first ? FirstFocus.here(child: playHere) : playHere,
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
      ),
    );
  }
}
