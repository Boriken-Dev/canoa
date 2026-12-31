import 'dart:async';

import 'package:caney/appearance.dart';
import 'package:caney/shell.dart';
import 'package:caney/text.dart';
import 'package:material_ui/material_ui.dart';

import '../player_controls.dart';
import '../values.dart';
import 'ask.dart';
import 'choices.dart';
import 'play_elsewhere.dart';
import 'said.dart';

/// What plays elsewhere or is on its way, while the person browses on: the title, the device, play or pause and stop;
/// a press on it calls [PlayElsewhere.onOpen]. It takes no room while there is nothing. It is for `ShellFrame.dock`.
class ElsewhereBar<T extends Object> extends StatelessWidget {
  const ElsewhereBar({super.key, required this.elsewhere});

  final PlayElsewhere<T> elsewhere;

  @override
  Widget build(BuildContext context) =>
      AskedOn(elsewhere: elsewhere, child: _bar(context));

  Widget _bar(BuildContext context) => ListenableBuilder(
    listenable: elsewhere,
    builder: (context, _) {
      final on = elsewhere.current;
      // What is on its way comes first: the device may hold another item as yet.
      final to = elsewhere.movingTo;
      final item = to == null ? on?.item : elsewhere.movingItem;
      final shown = to ?? on?.device;
      if (item == null || shown == null) return const SizedBox.shrink();
      final title = to == null ? on?.title : elsewhere.movingTitle;
      final words = AppWords.of(context);
      final look = LookTokens.of(context);
      final PlayerControls? player = on?.player;
      final state = player?.state.value;
      final pause = switch (state?.phase) {
        PlayerPhase.playing ||
        PlayerPhase.waiting ||
        PlayerPhase.opening => true,
        _ => false,
      };
      final can =
          state?.can.contains(pause ? PlayerAction.pause : PlayerAction.play) ??
          false;
      final device = oneLine(shown.name);
      final stop = on != null && stoppable(on);
      return Material(
        color: ShellLook.of(context).bar,
        child: DecoratedBox(
          decoration: BoxDecoration(
            border: Border(top: BorderSide(color: look.border)),
          ),
          child: Row(
            children: [
              Expanded(
                child: SideRow(
                  leading: Icon(shapeIcon(shown.shape), color: look.accent),
                  title: title == null ? device : oneLine(title),
                  subtitle: elsewhere.moving
                      ? movingSays(words, elsewhere)
                      : deviceSays(words, on!),
                  onTap: () => elsewhere.onOpen(item),
                ),
              ),
              // Somebody else's playing is not paused from here.
              if (on != null && !on.inOtherHands && !elsewhere.moving)
                ToolButton(
                  icon: pause ? Icons.pause : Icons.play_arrow,
                  tooltip: words(pause ? 'elsewhere.pause' : 'elsewhere.play'),
                  onPressed: can
                      ? () =>
                            unawaited(pause ? player!.pause() : player!.play())
                      : null,
                ),
              if (elsewhere.moving)
                ToolButton(
                  icon: Icons.close,
                  tooltip: words('elsewhere.cancelMove'),
                  onPressed: elsewhere.canCancel ? elsewhere.cancel : null,
                )
              else
                ToolButton(
                  icon: stop ? Icons.stop : Icons.close,
                  tooltip: stop
                      ? words('elsewhere.stopOn', {'device': device})
                      : words('elsewhere.close'),
                  onPressed: () => unawaited(elsewhere.stopThere()),
                ),
              const SizedBox(width: 8),
            ],
          ),
        ),
      );
    },
  );
}
