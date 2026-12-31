# caney_player: playing elsewhere

For a device that fetches and plays an item itself. Nothing here knows a protocol, a maker, an address or a format: the app gives states
and takes commands. The button, the list of devices, the picture's place and the bar are a library of their own:
[ELSEWHERE_WIDGETS.md](ELSEWHERE_WIDGETS.md).

A bar, a menu, keys and `NowPlaying` take `PlayerControls`, which `AppPlayer` and `ElsewherePlayer` both are (`AGENTS.md`).

## An example

A film or a channel goes to a device and back. `tv` is an `ElsewherePlayer` over the states of the app's own host. `tv` and `player`
outlive the page that shows the buttons: a `tv` disposed during a move ends it, and the film there.

```dart
final move = PlayMove<String>(                                   // the app's own id of an item
  here: MoveEndpoint.player(
    player,
    open: (film, {start, required paused}) => player.open(waysOf(film), start: start, paused: paused),
  ),
  there: MoveEndpoint.elsewhere(tv,
    // The host loads the film, standing paused. A live one goes by place.behind: position means nothing to a device.
    // ElsewhereLoad.taken(), .refused(why), or .inUse() where somebody else has the device and `replace` is false.
    load: (film, place, {required replace}) => host.load(film, place, replace: replace),
    // The host ends this film there, and no other. A load asked before starts nothing afterwards.
    stop: (film) => host.stop(film),                             // null, or why not
  ),
);

// "Play on the TV". `ask` puts the question where the load finds somebody else watching.
final away = await move.there(film, feedsBoth: true, mayReplace: (over) => ask(over));

// "Play here".
final home = await move.back(film, feedsBoth: true);
if (home.outcome == MoveOutcome.failed) say('It did not move');
if (home.reasons.contains(MoveReason.stillThere)) say('The television may still be playing');

move.dispose();                                                  // as `player` is disposed
```

## `ElsewherePlayer`

One player is one session with a device. Make another for another session.

```dart
final class ElsewherePlayer implements PlayerControls {
  ElsewherePlayer({required Stream<ElsewhereState> states, required FutureOr<bool> Function(ElsewhereCommand) take});
  ValueListenable<ElsewhereState> get reported;          // the last one taken: presence, reason, inHandsOf
  Object? get item;                                      // what the device has, or had; null: none yet, or somebody else's
  bool has(Object? item);                                // whether what it has may be this one
  Stream<ElsewhereCommandResult> get commandResults;     // one for every command asked for
  PlaybackPlace? get playhead;                           // for a move; kept when away or gone
  Future<void> dispose();
}

final class ElsewhereState {
  const ElsewhereState({PlayerPhase phase = PlayerPhase.idle, Object? item, int? order, Duration? position,
      Duration age = Duration.zero, Duration? length, bool isLive = false, PlayerStretch? liveRange, bool liveMoves = true,
      Duration? behind, DateTime? shownAt, double speed = 1, double volume = 1, bool muted = false,
      List<PlayerTrack> tracks = const [], List<PlayerSize> sizes = const [], PlayerSize? size, bool held = false,
      Set<PlayerAction> can = const {}, String? inHandsOf, String? reason});
  const ElsewhereState.away(String? reason);             // it does not answer and is being tried again
  const ElsewhereState.gone(String reason);              // over for this player
  final ElsewherePresence presence;                      // present, away, gone
}

final class PlaybackPlace {                              // all that is known of where an item is
  const PlaybackPlace({Duration? position, bool isLive = false, Duration? behind, DateTime? shownAt});
}

sealed class ElsewhereCommand { final PlayerAction action; }
ElsewherePlay() ElsewherePause() ElsewhereSeek(Duration to) ElsewhereNewest() ElsewhereSpeed(double speed)
ElsewhereVolume(double volume) ElsewhereMute(bool muted) ElsewhereHold(PlayerSize? size)
ElsewhereTrack(TrackKind kind, String id)  ElsewhereTrack.withoutSubtitles()     // id null

final class ElsewhereCommandResult { final ElsewhereCommand command; final ElsewhereCommandOutcome outcome; }
enum ElsewhereCommandOutcome { applied, corrected, superseded, refused, timedOut, unavailable }
```

**What a state says.** Give a new one whenever something changes, with its `age` as it arrives: how long ago it was so. Ask the device
for one after the computer wakes and after the link comes again. `position`, `length` and `liveRange` count from the item's own
beginning. Lists and sets are not changed after they are given.

- `item` is the app's own id of what the device has, compared by `==`. Name it in every state where anything is on: any phase but
  `idle` without one is somebody else's. An `idle` one without it keeps the item and the place. A state of another item starts with no
  place.
- `order` is a number that grows from state to state, where the host's link sends one: a state with a lower one is passed over, and it
  may start anew after `away`. Without it, a state made 0.5 s or more before the last one taken (going by `age`) is passed over.
- `liveMoves` is false where the beginning of `liveRange` stays: a recording still being made.
- `reason` of a `failed` state is the host's words, in `state.value.failures`.
- `can` is what has an effect now; a command not in it is `unavailable` and is not sent. Where it lists `play` or `pause`, both count.
- `inHandsOf` is the host's words for who has the session; the player does nothing about it.

**The place** is counted on from a state's arrival by a steady clock: only while playing, times `speed`, and held within the length or
the live range. The live range moves on at the clock's pace, paused too. It is counted on however long no state comes: the device plays
on while this computer sleeps or its page is hidden. That the link to the host is lost is the app's to say, by `away`. The last place a
state had stays until another comes: a state with none leaves it standing. While it plays, a new state under a second off does not move
the place at once: it runs a quarter slower or faster until it is right. Anything else moves it at once, a pause by the device's own
remote too. A photo, or anything with no place, gives an `item` of its own and no `position`: `length` and `seekable` are then null and
`position` reads zero.

**A command** shows at once; while a seek, a play or a pause is out the place holds. `take` answers whether the device took it; deliver
them in the order it is called. Of several for one control only the last counts, and at most four a second are sent. One is over when:

- a state made since it was sent says what was asked, or the device already did: `applied`;
- a state made 2 s or more after it was taken says otherwise, unless the device is opening or waiting: `corrected`. For `toNewest` this
  is `applied`: the device's own newest place is taken;
- `take` answered false or threw: `refused`;
- 5 s have passed since it was asked for: `timedOut` where it was not taken or no state has come since it was sent, else `corrected`.
  A choice of a track has 15 s, and so has a command the device is opening or waiting on, and a seek it has said nothing about;
- the device went away or is gone, has another item, or the player was disposed: `unavailable`.

In each but the first the device's own word is shown again. While a track is chosen its kind is in `state.value.choosing` and the old
one stays marked.

**Away**, or a stream that errs or ends: the last state stands, nothing is counted on and nothing can be asked (`can` is empty). The next
state takes it up again. **Gone**: `state.value.phase` is `ended`, `failures` has the reason as `PlayerProblem.unreachable` with no way,
and later states are ignored.

`stoodStill` counts while the device says it is waiting after it has played or stood paused. A host that says nothing is not a stall.
`buffered` is null and `subtitles` empty: the device draws its own.

## `PlayMove`: there and back

```dart
final class PlayMove<T> {                        // T: the app's own id of an item
  PlayMove({required MoveEndpoint<T> here, required MoveEndpoint<T> there,
      Duration patience = const Duration(seconds: 30)});       // for each load and each going on; a stop has 2 s
  Future<MoveResult> there(T item, {required bool feedsBoth,
      FutureOr<bool?> Function(Future<void> over)? mayReplace});   // "A device in use", below
  Future<MoveResult> back(T item, {required bool feedsBoth});
  ValueListenable<MoveStage?> get stage;         // loading, stopping, starting, restoring; null: nothing under way
  bool cancel();                                 // false once it is too late: see "The order"
  bool get canCancel;                            // whether cancel would take: read it again as stage changes
  void dispose();                                // as you dispose the player here
}

final class MoveEndpoint<T> {
  const MoveEndpoint({required PlaybackPlace? Function() place,
      required FutureOr<MoveLoad> Function(T item, PlaybackPlace? place) load,
      required FutureOr<String?> Function(T item, {required bool paused}) goOn,   // null for done, or why not
      required FutureOr<String?> Function(T item) stop,
      bool Function(T item)? has, bool Function()? paused, bool Function()? silenced});
  factory MoveEndpoint.player(AppPlayer player,
      {required FutureOr<PlayerWay?> Function(T item, {Duration? start, required bool paused}) open,
      bool Function(T item)? has});      // whether it has that item now; null: always
  factory MoveEndpoint.elsewhere(ElsewherePlayer device,
      {required FutureOr<ElsewhereLoad> Function(T item, PlaybackPlace? place, {required bool replace}) load,
      required FutureOr<String?> Function(T item) stop});
}
final class MoveLoad { const MoveLoad.paused({bool atNewest = false}); const MoveLoad.playing(); const MoveLoad.refused(String reason);
    const MoveLoad.inUse(FutureOr<MoveLoad> Function() replace); }   // nothing loaded; `replace` asks again
final class ElsewhereLoad { const ElsewhereLoad.taken({int? from}); const ElsewhereLoad.refused(String reason);
    const ElsewhereLoad.inUse(); }                                    // somebody else has the device

final class MoveResult { final MoveOutcome outcome; final Set<MoveReason> reasons; final String? detail; final bool sourceGoesOn; }
enum MoveOutcome { moved, cancelled, failed, busy }
enum MoveReason { anotherItem, refused, noAnswer, error, stillThere, silenced, atNewest, inUse }
enum MoveStage { loading, stopping, starting, restoring }
```

**The order.** The destination loads the item, standing paused. What follows depends on what there is to go back to.

- **`there` with `feedsBoth`**: the player here goes on while the device loads and is told to play, and stops only once the device says it
  plays. Filling its buffer is not playing yet, and may take many seconds. Both may be heard for as long as that word takes to arrive,
  well under a second or so. A device that does not play within `patience`, refuses or takes another item is stopped, and the player here
  never was. `stage`: `loading`, `starting`, `stopping`.
- **`there` without `feedsBoth`**, for a host that cannot send to both: the source stops first, then the device loads and goes on.
- **`back`**: the device stops, then here goes on. With `feedsBoth` here loads while the device still plays.

In the last two nothing is left to go back to without a gap, so a move is `moved` once the destination plays or says it is filling its
buffer to. A destination that can only play at once answers `MoveLoad.playing` and goes the same way. A device's own mute is never used:
people in the room would see it, and a lost unmute would leave it silent.

**`cancel()`** works until the destination plays; where the source stops first, until the destination is told to go on.

**Play here comes first.** `back` waits 2 s for the device to stop. Then it plays here all the same, and says `stillThere`.

**The place** is where the source was at the press: a film starts there, and what is played here while the device gets going is seen
again there. A live item goes as far behind its newest as it was. Where only the time of day is known (`shownAt`), `MoveEndpoint.player`
goes that long ago, if the range here reaches so far; else it plays at the newest and says `atNewest`. What was paused arrives paused;
`there` with `feedsBoth` also passes on a pause or a play pressed here meanwhile.

**A device in use.** A host that finds somebody else on the device only at the load (they began in between) answers
`ElsewhereLoad.inUse()` while `replace` is false, and nothing is loaded. `mayReplace` is then asked, for as long as the person
takes: true loads again with `replace` true, false cancels the move, and the player here goes on. Null, or no `mayReplace`, is a
failure with `MoveReason.inUse`, as is `inUse` again after a yes. `over` completes where the move no longer waits (a cancel, say):
take the question away then. A source that was stopped first is loaded again, as after any failure.

**Another item.** `has` false for the source means someone else's item is there. At the press the move fails with `anotherItem` and
nothing is touched. Found later, the source is not stopped. A device that takes another item as it is told to go on fails the move too,
and the source goes on.

**When a step fails or the person cancels,** the destination is stopped and a source that had been stopped is loaded again where it was.
`sourceGoesOn` is true where the source was never stopped or goes again. It is false where it may be stopped: a `stop` that did not
answer, a load that failed, or a destination, told to go on with the source stopped for it, that did not confirm it stopped. Say so
then, and let the person choose. `reasons` holds all there is to say: `noAnswer` and `stillThere` may both be so. With `feedsBoth`, a
cancel while the destination only loads does not wait for its stop; any other waits for it, so that the host has let go.

**`silenced`** means playing without sound: a browser gives sound to a press, and this one was long ago. Offer `PlayerControls.hear`
(an `ElsewherePlayer` is never silenced, and its `hear` does nothing). A move
that failed or was cancelled says it too, of a player here that it started again.

**`MoveEndpoint.player`** closes the player to stop it and opens with your `open`. With `has`, a
move reads its place and closes it only while it has the item moved, for an app that opens another during one. The sound and
subtitles the person had as it was stopped are chosen again for the same item. An `open` that waits for something first (an address,
say) opens nothing once the move was cancelled. A player still paused a second after it was told to play was paused by the person:
the move is made.

**`MoveEndpoint.elsewhere`** reads how the device stands from states made after your `load` was asked for that name the item. Where
`load` answers `from`, only those with that `order` or a higher one.

**The callbacks of your own endpoint** promise what the rest rests on:

- `load` answers `paused` only once it stands, and nothing but `goOn` may then make it heard, however late it comes.
- `goOn` answers once it is so, playing and not only filling its buffer, and does it to no other item. (`MoveEndpoint.elsewhere`
  takes filling for playing where the source is already stopped.)
- `stop` answering null means that item is stopped for good: nothing asked before starts it afterwards. It stops no other. A device
  that is gone has nothing to stop.

## In an app's tests

`package:caney_player/testing.dart`:

```dart
final class ScriptedElsewhere {
  ScriptedElsewhere();
  late final ElsewherePlayer player;
  final List<ElsewhereCommand> asked;                    // what was sent
  FutureOr<bool> Function(ElsewhereCommand) take;        // answers true until replaced
  void show(ElsewhereState state);
  Future<void> dispose();
}
```

Drive it with a fake clock (`fakeAsync`): the player's clock and timers follow it. A `StandInPlayer` changes no state by itself: a
move to it ends once the test shows it `playing`.
