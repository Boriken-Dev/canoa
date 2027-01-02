import 'dart:math' as math;

import 'package:caney/appearance.dart';
import 'package:caney/shell.dart';
import 'package:material_ui/material_ui.dart';

import '../elsewhere_state.dart';
import '../values.dart';
import 'ask.dart';
import 'choices.dart';
import 'play_elsewhere.dart';
import 'said.dart';

/// Where the picture is, for a page of [item]. [builder] is given null while the picture is to be shown here, and
/// else what stands in its place: [picture], what the device does, "Play here" and "Stop there". While a move is under
/// way it offers to cancel that, over a picture that stays too.
///
/// ```dart
/// builder: (context, away) => away ?? PictureSurface(host: player.host)
/// ```
///
/// In a `PictureFrame` give it as `ground`, with a null `picture`, so that a remote reaches its buttons.
class ElsewherePlace<T extends Object> extends StatelessWidget {
  const ElsewherePlace({
    super.key,
    required this.elsewhere,
    required this.item,
    this.picture,
    required this.builder,
  });

  final PlayElsewhere<T> elsewhere;
  final T item;

  /// The item's own picture, given a box to fill: an `AppPicture`.
  final Widget? picture;

  final Widget Function(BuildContext context, Widget? away) builder;

  @override
  Widget build(BuildContext context) =>
      AskedOn(elsewhere: elsewhere, child: _place(context));

  Widget _place(BuildContext context) => ListenableBuilder(
    listenable: elsewhere,
    builder: (context, _) {
      final away = elsewhere.isElsewhere(item)
          ? _Away<T>(elsewhere: elsewhere, item: item, picture: picture)
          : null;
      // A picture stays here while the move is under way: a line over it, for where a page fills the window.
      final onItsWay =
          away == null && elsewhere.moving && elsewhere.movingItem == item;
      // The picture keeps its place in the tree as the line comes and goes.
      return Stack(
        fit: StackFit.passthrough,
        children: [
          builder(context, away),
          if (onItsWay)
            Positioned(
              top: 0,
              left: 0,
              right: 0,
              child: _OnItsWay<T>(elsewhere: elsewhere),
            ),
        ],
      );
    },
  );
}

class _OnItsWay<T extends Object> extends StatelessWidget {
  const _OnItsWay({required this.elsewhere});

  final PlayElsewhere<T> elsewhere;

  @override
  Widget build(BuildContext context) {
    final look = LookTokens.of(context);
    return SafeArea(
      child: Center(
        child: Padding(
          padding: const EdgeInsets.all(8),
          child: Material(
            color: look.bg,
            borderRadius: BorderRadius.circular(8),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 6),
              child: Wrap(
                alignment: WrapAlignment.center,
                crossAxisAlignment: WrapCrossAlignment.center,
                spacing: 8,
                children: [
                  Semantics(
                    liveRegion: true,
                    child: Text(
                      movingSays(AppWords.of(context), elsewhere),
                      textAlign: TextAlign.center,
                      style: TextStyle(color: look.text),
                    ),
                  ),
                  _CancelMove(elsewhere: elsewhere),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Gives up the move under way, for as long as it can be.
class _CancelMove extends StatelessWidget {
  const _CancelMove({required this.elsewhere});

  final PlayElsewhere<Object> elsewhere;

  @override
  Widget build(BuildContext context) => HeldBack(
    // It comes where the press that began the move may have been.
    child: TextButton(
      onPressed: elsewhere.canCancel ? elsewhere.cancel : null,
      child: Text(AppWords.of(context)('elsewhere.cancelMove')),
    ),
  );
}

class _Away<T extends Object> extends StatelessWidget {
  const _Away({
    required this.elsewhere,
    required this.item,
    required this.picture,
  });

  final PlayElsewhere<T> elsewhere;
  final T item;
  final Widget? picture;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: elsewhere,
    builder: (context, _) {
      final on = elsewhere.current;
      // On the way to a device, from here or from another one.
      final coming = elsewhere.movingTo != null && elsewhere.movingItem == item;
      if (!coming && on == null) return const SizedBox.shrink();
      final words = AppWords.of(context);
      final look = LookTokens.of(context);
      final text = Theme.of(context).textTheme;
      final reason = on == null || elsewhere.moving ? null : deviceReason(on);
      final phase = on?.player.state.value.phase;
      final waits =
          elsewhere.moving ||
          on?.player.reported.value.presence == ElsewherePresence.away ||
          phase == PlayerPhase.opening ||
          phase == PlayerPhase.waiting;
      final muted = text.bodyMedium?.copyWith(color: look.muted);
      return Material(
        color: look.bg,
        child: SafeArea(
          child: LayoutBuilder(
            builder: (context, room) => Center(
              child: SingleChildScrollView(
                primary: false,
                padding: const EdgeInsets.all(16),
                // The buttons go as a move begins and come back where it fails: a remote gets them again.
                child: FirstFocus(
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      // In a low place the words and the buttons come first.
                      if (picture != null && room.maxHeight >= 240)
                        Padding(
                          padding: const EdgeInsets.only(bottom: 16),
                          child: SizedBox(
                            width: math.min(360, room.maxWidth - 32),
                            height: math.min(240, room.maxHeight * .4),
                            child: picture,
                          ),
                        ),
                      Semantics(
                        liveRegion: true,
                        child: Text(
                          coming
                              ? movingSays(words, elsewhere)
                              : deviceSays(words, on!),
                          textAlign: TextAlign.center,
                          style: text.titleMedium?.copyWith(color: look.text),
                        ),
                      ),
                      if (reason != null)
                        Padding(
                          padding: const EdgeInsets.only(top: 4),
                          child: Text(
                            reason,
                            textAlign: TextAlign.center,
                            style: muted,
                          ),
                        ),
                      if (elsewhere.moving && elsewhere.movingTo == null)
                        Padding(
                          padding: const EdgeInsets.only(top: 4),
                          child: Text(
                            movingSays(words, elsewhere),
                            style: muted,
                          ),
                        ),
                      if (waits)
                        Padding(
                          padding: const EdgeInsets.only(top: 12),
                          child: SizedBox.square(
                            dimension: 24,
                            child: CircularProgressIndicator(
                              strokeWidth: 3,
                              value: MediaQuery.disableAnimationsOf(context)
                                  ? .75
                                  : null,
                            ),
                          ),
                        ),
                      if (elsewhere.moving && !elsewhere.stopping)
                        Padding(
                          padding: const EdgeInsets.only(top: 16),
                          child: _CancelMove(elsewhere: elsewhere),
                        ),
                      if (!elsewhere.moving)
                        Padding(
                          padding: const EdgeInsets.only(top: 16),
                          child: HereOrThere<T>(
                            elsewhere: elsewhere,
                            page: item,
                            alignment: MainAxisAlignment.center,
                            first: true,
                          ),
                        ),
                    ],
                  ),
                ),
              ),
            ),
          ),
        ),
      );
    },
  );
}
