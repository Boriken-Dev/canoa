import 'values.dart';

/// A request for the device. The app turns it into the device's own.
sealed class ElsewhereCommand {
  const ElsewhereCommand(this.action);

  /// What the state's `can` must hold for it to be sent.
  final PlayerAction action;
}

final class ElsewherePlay extends ElsewhereCommand {
  const ElsewherePlay() : super(PlayerAction.play);
}

final class ElsewherePause extends ElsewhereCommand {
  const ElsewherePause() : super(PlayerAction.pause);
}

final class ElsewhereSeek extends ElsewhereCommand {
  const ElsewhereSeek(this.to) : super(PlayerAction.seek);

  /// From the item's own beginning.
  final Duration to;
}

final class ElsewhereNewest extends ElsewhereCommand {
  const ElsewhereNewest() : super(PlayerAction.toNewest);
}

final class ElsewhereSpeed extends ElsewhereCommand {
  const ElsewhereSpeed(this.speed) : super(PlayerAction.speed);
  final double speed;
}

final class ElsewhereVolume extends ElsewhereCommand {
  const ElsewhereVolume(this.volume) : super(PlayerAction.volume);
  final double volume;
}

final class ElsewhereMute extends ElsewhereCommand {
  const ElsewhereMute(this.muted) : super(PlayerAction.mute);
  final bool muted;
}

final class ElsewhereTrack extends ElsewhereCommand {
  const ElsewhereTrack(this.kind, String this.id) : super(PlayerAction.track);

  const ElsewhereTrack.withoutSubtitles()
    : kind = TrackKind.subtitles,
      id = null,
      super(PlayerAction.withoutSubtitles);

  final TrackKind kind;

  /// The [PlayerTrack.id] the state gave; null: none.
  final String? id;
}

final class ElsewhereHold extends ElsewhereCommand {
  const ElsewhereHold(this.size) : super(PlayerAction.hold);

  /// Null: automatic.
  final PlayerSize? size;
}

/// What became of a command. All but [applied] leave the device's own word shown.
enum ElsewhereCommandOutcome {
  /// Taken, and the device's state says so.
  applied,

  /// Taken, and the device's state says otherwise: a rounded level, another place.
  corrected,

  /// A later command of the same control took its place.
  superseded,

  /// The app's callback answered false, or threw.
  refused,

  /// Nothing answered for 5 s.
  timedOut,

  /// Not to be had: not in `can`, or the device went away, is gone or the player was disposed.
  unavailable,
}

final class ElsewhereCommandResult {
  const ElsewhereCommandResult(this.command, this.outcome);
  final ElsewhereCommand command;
  final ElsewhereCommandOutcome outcome;
}
