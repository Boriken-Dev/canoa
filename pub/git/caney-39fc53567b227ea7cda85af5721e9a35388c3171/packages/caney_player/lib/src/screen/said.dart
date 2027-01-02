import 'package:caney/appearance.dart';
import 'package:caney/shell.dart';
import 'package:caney/text.dart';
import 'package:flutter/foundation.dart';

import '../elsewhere_state.dart';
import '../play_move.dart';
import '../values.dart';
import 'play_elsewhere.dart';

/// What a move under way is doing, in one line, or in two where it is [slow] to start.
String movingSays(
  AppWords words,
  PlayElsewhere<Object> elsewhere, {
  bool slow = true,
}) {
  final to = elsewhere.movingTo;
  if (to == null) {
    return words(
      elsewhere.stopping ? 'elsewhere.stopping' : 'elsewhere.moving',
    );
  }
  final args = {'device': oneLine(to.name)};
  return [
    words('elsewhere.starting', args),
    if (slow && elsewhere.takingLong) words(slowKey(elsewhere), args),
  ].join(' ');
}

/// The words for a slow start: a device that says it has something is awake.
String slowKey(PlayElsewhere<Object> elsewhere) {
  final on = elsewhere.current;
  final report = on?.player.reported.value;
  final awake =
      on?.device.id == elsewhere.movingTo?.id &&
      report?.presence == ElsewherePresence.present &&
      switch (report?.phase) {
        PlayerPhase.waiting ||
        PlayerPhase.paused ||
        PlayerPhase.playing => true,
        _ => false,
      };
  return awake ? 'elsewhere.slowAwake' : 'elsewhere.slow';
}

/// What the device does with the item, in one line.
String deviceSays(AppWords words, PlayingOn<Object?> on) {
  final report = on.player.reported.value;
  String say(String key, [String? who]) =>
      words('elsewhere.$key', {'device': oneLine(on.device.name), 'who': ?who});
  if (report.presence == ElsewherePresence.gone) return say('gone');
  if (report.presence == ElsewherePresence.away) return say('notAnswering');
  final holder = report.inHandsOf;
  if (holder != null) return say('theirsNamed', oneLine(holder));
  if (on.inOtherHands) return say('theirs');
  return say(switch (on.player.state.value.phase) {
    PlayerPhase.failed => 'failedOn',
    PlayerPhase.ended => 'endedOn',
    PlayerPhase.opening => 'starting',
    PlayerPhase.waiting => 'waiting',
    PlayerPhase.paused => 'pausedOn',
    PlayerPhase.playing => 'playingOn',
    // Idle before it ever had the item is on the way; after, it was stopped there.
    PlayerPhase.idle => on.player.item == null ? 'starting' : 'stoppedOn',
  });
}

/// The host's words for why it is over or could not play, where it gave some.
String? deviceReason(PlayingOn<Object?> on) {
  final report = on.player.reported.value;
  final state = on.player.state.value;
  final reason = report.presence == ElsewherePresence.gone
      ? report.reason
      : state.phase == PlayerPhase.failed
      ? state.failures.lastOrNull?.detail
      : null;
  return reason == null || reason.isEmpty ? null : oneLine(reason, most: 400);
}

/// What a move came to, for the person.
@immutable
final class MoveMessage {
  const MoveMessage(this.text, {required this.kind, this.action});

  final String text;
  final NoticeKind kind;

  /// Turns the sound on, where a browser started without it.
  final NoticeAction? action;

  /// One with an [action] stays until it is pressed or dismissed.
  void showIn(ShellNotices notices) => notices.show(
    text,
    kind: kind,
    action: action,
    duration: action == null ? null : ShellNotices.stays,
  );

  @override
  String toString() => text;
}

/// [result] of a move with [device] in words; null where the screen says it all. [hear] is the player's
/// `AppPlayer.hear`, offered where it plays without sound.
MoveMessage? moveMessage(
  AppWords words,
  MoveResult result, {
  required String device,
  VoidCallback? hear,
}) {
  final name = oneLine(device);
  String say(String key, [String? why]) =>
      words('elsewhere.$key', {'device': name, 'why': ?why});
  final reasons = result.reasons;
  final detail = oneLine(result.detail ?? '', most: 400);
  final another = reasons.contains(MoveReason.anotherItem);
  final said = [
    if (result.outcome == MoveOutcome.busy) say('busy'),
    if (result.outcome == MoveOutcome.failed)
      if (another)
        say('anotherItem')
      else if (reasons.contains(MoveReason.noAnswer))
        say('noAnswer')
      else if (reasons.contains(MoveReason.error))
        say('error')
      else if (reasons.contains(MoveReason.inUse))
        say('wasInUse')
      else if (detail.isNotEmpty)
        say('refused', detail)
      else
        say('didNotMove'),
    if (reasons.contains(MoveReason.stillThere)) say('stillThere'),
    if (reasons.contains(MoveReason.silenced)) say('silenced'),
    if (reasons.contains(MoveReason.atNewest)) say('atNewest'),
    // What was not moved may not be going on where it was.
    if ((result.outcome == MoveOutcome.failed && !another ||
            result.outcome == MoveOutcome.cancelled) &&
        !result.sourceGoesOn)
      say('mayHaveStopped'),
  ];
  if (said.isEmpty) return null;
  return MoveMessage(
    said.join(' '),
    kind: result.outcome == MoveOutcome.failed
        ? NoticeKind.error
        : reasons.contains(MoveReason.stillThere) ||
              result.outcome == MoveOutcome.cancelled
        ? NoticeKind.warning
        : NoticeKind.info,
    action: reasons.contains(MoveReason.silenced) && hear != null
        ? NoticeAction(label: words('elsewhere.hear'), onPressed: hear)
        : null,
  );
}
