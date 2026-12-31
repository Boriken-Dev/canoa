import 'dart:async';

import 'package:caney/appearance.dart';
import 'package:caney/shell.dart';
import 'package:material_ui/material_ui.dart';

import 'ask.dart';
import 'device_list.dart';
import 'devices.dart';
import 'play_elsewhere.dart';
import 'said.dart';

/// The button among a player's others that opens the devices [item] can play on. It is marked while something
/// plays elsewhere; while a move is under way it shows that and says where to, and the list offers to cancel.
///
/// It is there unless there is no network to look in and no device is used: devices that come and go do not move it,
/// and what a person can set right is read in the list.
class ElsewhereButton<T extends Object> extends StatelessWidget {
  const ElsewhereButton({
    super.key,
    required this.elsewhere,
    required this.item,
    this.title,
    this.start,
    this.size,
    this.iconSize,
    this.color,
    this.focusNode,
    this.autofocus = false,
  });

  final PlayElsewhere<T> elsewhere;

  /// The item of the page it is on: a press on a device takes it there.
  final T item;

  /// The item's name, for the bar.
  final String? title;

  /// Where it begins on a device when the player here does not have it and no device does; null: at its beginning.
  final Duration? start;

  /// As [ToolButton]'s: its side, its icon's size and its colour at rest, to be as the buttons beside it.
  final double? size, iconSize;
  final Color? color;
  final FocusNode? focusNode;
  final bool autofocus;

  @override
  Widget build(BuildContext context) =>
      AskedOn(elsewhere: elsewhere, child: _button(context));

  Widget _button(BuildContext context) => ListenableBuilder(
    listenable: elsewhere,
    builder: (context, _) {
      final words = AppWords.of(context);
      final on = elsewhere.current;
      final moving = elsewhere.moving;
      if (on == null &&
          !moving &&
          elsewhere.search.value.why == const NoDevices.noNetwork()) {
        return const SizedBox.shrink();
      }
      return Stack(
        alignment: Alignment.center,
        children: [
          ToolButton(
            size: size,
            iconSize: iconSize,
            color: color,
            focusNode: focusNode,
            autofocus: autofocus,
            icon: on == null || elsewhere.movingTo != null
                ? Icons.connected_tv_outlined
                : Icons.connected_tv,
            tooltip: moving
                ? movingSays(words, elsewhere)
                : on == null
                ? words('elsewhere.button')
                : deviceSays(words, on),
            // Marked once it has moved, not while it is on its way.
            selected: on == null || elsewhere.movingTo != null ? null : true,
            onPressed: () => unawaited(
              showPlayDevices(
                context,
                elsewhere,
                item: item,
                title: title,
                start: start,
              ),
            ),
          ),
          // Over the button, which keeps its place in the tree and so its focus.
          if (moving)
            Positioned.fill(
              child: IgnorePointer(
                child: ExcludeSemantics(
                  child: Padding(
                    padding: const EdgeInsets.all(2),
                    child: CircularProgressIndicator(
                      strokeWidth: 2,
                      value: MediaQuery.disableAnimationsOf(context)
                          ? .75
                          : null,
                    ),
                  ),
                ),
              ),
            ),
        ],
      );
    },
  );
}
