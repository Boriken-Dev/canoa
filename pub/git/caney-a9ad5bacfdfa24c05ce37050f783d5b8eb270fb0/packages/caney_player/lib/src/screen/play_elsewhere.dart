import 'dart:async';

import 'package:flutter/foundation.dart';

import '../app_player.dart';
import '../elsewhere_player.dart';
import '../elsewhere_state.dart';
import '../play_move.dart';
import '../values.dart';
import 'ask.dart';
import 'devices.dart';

/// What the app's host gives for one device: the player made for it, and what a move asks.
final class DeviceLink<T> {
  const DeviceLink({
    required this.player,
    required this.load,
    required this.stop,
  });

  /// A new one for each link. [PlayElsewhere] disposes it as it lets the device go, and not before a stop it asked for
  /// has answered or been given up on. Its states give the current one to each new listener and outlive a lost link: a
  /// stream that ends says "Trying again" for ever. `inHandsOf` is null while the session is this person's own.
  final ElsewherePlayer player;

  /// As [MoveEndpoint.elsewhere]'s. `replace`: the person has agreed to replace what somebody else has there; else
  /// answer [ElsewhereLoad.inUse] where somebody does, and they are asked.
  final FutureOr<ElsewhereLoad> Function(
    T item,
    PlaybackPlace? place, {
    required bool replace,
  })
  load;

  /// Ends [T] there and no other; null, or why not. A device that is gone has nothing to stop: null.
  final FutureOr<String?> Function(T item) stop;
}

/// What plays on a device, or is on its way there.
final class PlayingOn<T> {
  const PlayingOn._(this.device, this.item, this.title, this.player);

  final PlayDevice device;
  final T item;
  final String? title;
  final ElsewherePlayer player;

  /// Somebody else has the device: nothing there is paused or stopped from here.
  bool get inOtherHands =>
      player.reported.value.inHandsOf != null || !player.has(item);
}

/// Whether something of ours is on the device, and it answers. Else it has a place and nothing to stop.
bool oursThere(PlayingOn<Object?> on) =>
    !on.inOtherHands &&
    on.player.reported.value.presence == ElsewherePresence.present;

/// Whether what was sent there is over: it ended, failed or was stopped on the device.
bool overThere(PlayingOn<Object?> on) =>
    on.player.item != null &&
    switch (on.player.state.value.phase) {
      PlayerPhase.ended || PlayerPhase.failed || PlayerPhase.idle => true,
      PlayerPhase.opening ||
      PlayerPhase.playing ||
      PlayerPhase.paused ||
      PlayerPhase.waiting => false,
    };

/// Whether ours played to its end there. A device that is gone reads as ended too, and keeps its place.
bool endedThere(PlayingOn<Object?> on) =>
    oursThere(on) && on.player.state.value.phase == PlayerPhase.ended;

/// Whether there is something on the device that a stop would end.
bool stoppable(PlayingOn<Object?> on) => oursThere(on) && !overThere(on);

/// One device that is held, and where the item was while it was ours.
final class _Side<T> {
  _Side(this.on, this.link, this._changed, this._left) {
    endpoint = MoveEndpoint<T>.elsewhere(link.player, load: _load, stop: _stop);
    link.player.state.addListener(_look);
    link.player.reported.addListener(_look);
    link.player.position.addListener(_keep);
    _keep();
  }

  final PlayingOn<T> on;
  final DeviceLink<T> link;
  late final MoveEndpoint<T> endpoint;
  final VoidCallback _changed;

  /// Whether the person has left: nothing is loaded after that.
  final bool Function() _left;
  PlaybackPlace? place;

  /// Whether the person has agreed, before the load under way, to replace what is there.
  bool agreed = false;

  /// The stop asked last: the device is not let go before it has answered.
  Future<String?>? _stopping;

  FutureOr<ElsewhereLoad> _load(
    T item,
    PlaybackPlace? place, {
    required bool replace,
  }) => _left()
      ? const ElsewhereLoad.refused('left')
      : link.load(item, place, replace: replace || agreed);

  Future<String?> _stop(T item) =>
      _stopping = Future<String?>.sync(() => link.stop(item));

  /// This side as the source of a move. It is looked at again as its stop is asked, the wait before that being long:
  /// what is no longer ours there, or does not answer, is sent nothing. [mayGoOn] is called for one that does not
  /// answer.
  MoveEndpoint<T> asSource(VoidCallback mayGoOn) => MoveEndpoint<T>.elsewhere(
    link.player,
    load: (item, place, {required replace}) => oursThere(on)
        ? _load(item, place, replace: replace)
        : const ElsewhereLoad.refused('left'),
    stop: (item) {
      if (!oursThere(on)) {
        if (on.player.reported.value.presence == ElsewherePresence.away) {
          mayGoOn();
        }
        return null;
      }
      if (!overThere(on)) return _stop(item);
      // Over there by now: it goes whatever is answered.
      unawaited(_stop(item).catchError((Object _) => null));
      return null;
    },
  );

  /// Asks a stop no move waits for; false where it was not confirmed in time.
  Future<bool> stopped() async {
    try {
      return await _stop(on.item).timeout(_stopWait) == null;
    } on Object {
      return false;
    }
  }

  void _keep() {
    if (!on.inOtherHands) place = link.player.playhead ?? place;
  }

  void _look() {
    _keep();
    _changed();
  }

  void dispose() {
    link.player.state.removeListener(_look);
    link.player.reported.removeListener(_look);
    link.player.position.removeListener(_keep);
    unawaited(_release());
  }

  Future<void> _release() async {
    try {
      await _stopping?.timeout(_stopWait);
    } on Object {
      // Given up on.
    }
    await link.player.dispose();
  }
}

/// A stop that no move waits for has this long, as a move's does.
const _stopWait = Duration(seconds: 2);

/// A device that slept may take many seconds more: past this the person is told.
const _slowAfter = Duration(seconds: 10);

/// Playing on another device, for what a person sees of it: it holds the one device in use and makes the moves there
/// and back with [PlayMove]. Keep one beside the player here; both outlive the pages. It tells its listeners when
/// anything a button, a list or a bar shows has changed. [T] is the app's own id of an item, compared by `==`.
class PlayElsewhere<T extends Object> extends ChangeNotifier {
  /// Over [here], the player on this device. [open] opens an item on it, as [MoveEndpoint.player]'s: the app opens it
  /// through [openHere] only, never by this or by [AppPlayer.open], as what is here is known by it.
  PlayElsewhere({
    required this.search,
    required AppPlayer here,
    required FutureOr<PlayerWay?> Function(
      T item, {
      Duration? start,
      required bool paused,
    })
    open,
    required this._connect,
    required this.onOpen,
    this.listShown,
    this.onMoved,
    this.feedsBoth,
    this.patience = const Duration(seconds: 30),
  }) : _open = open,
       _hereNow = Listenable.merge([here.state, here.pictureThere]),
       _phaseHere = (() => here.state.value.phase),
       _pictureHere = (() => here.pictureThere.value) {
    _local = MoveEndpoint<T>.player(
      here,
      open: (item, {start, required paused}) => _leftNow()
          ? null
          : _opens(item, () => open(item, start: start, paused: paused)),
      has: (item) => _here == item,
    );
    _listen();
  }

  /// Over a player of the app's own, that is no [AppPlayer]. [here] is what a move does with it, [phase] what it does
  /// now, and [open] opens an item on it for [openHere] alone: a move uses the load of [here].
  PlayElsewhere.over({
    required this.search,
    required MoveEndpoint<T> here,
    required ValueListenable<PlayerPhase> phase,
    required this._open,
    required this._connect,
    required this.onOpen,
    this.listShown,
    this.onMoved,
    this.feedsBoth,
    this.patience = const Duration(seconds: 30),
  }) : _hereNow = phase,
       _phaseHere = (() => phase.value),
       _pictureHere = (() => false) {
    _local = MoveEndpoint<T>(
      place: here.place,
      load: (item, place) => _leftNow()
          ? const MoveLoad.refused('left')
          : _opens(item, () => here.load(item, place)),
      goOn: here.goOn,
      stop: here.stop,
      has: (item) => _here == item && (here.has?.call(item) ?? true),
      paused: here.paused,
      silenced: here.silenced,
    );
    _listen();
  }

  void _listen() {
    search.addListener(_changed);
    _hereNow.addListener(_hereChanged);
  }

  /// The devices there are, or why none can be found.
  final ValueListenable<DeviceSearch> search;

  /// Tells as what the player here does changes.
  final Listenable _hereNow;
  final PlayerPhase Function() _phaseHere;

  /// Whether a way that has not begun yet shows its picture already.
  final bool Function() _pictureHere;

  /// Shows the player's page of an item: for a press on the bar, and "Play here" on the page of another.
  final void Function(T item) onOpen;

  /// The list of devices opened or closed: an app that searches only then does it here.
  final void Function(bool shown)? listShown;

  /// What a move came to, and the device it was with: for `moveMessage`.
  final void Function(MoveResult result, PlayDevice device)? onMoved;

  /// [PlayMove.there]'s and [PlayMove.back]'s, asked as each move to or from [PlayDevice] begins: false for a host
  /// that cannot send to it and to here at once. Null: true. It answers at once, as [playHere] acts in the press:
  /// what takes longer to know is learned in `connect`.
  final bool Function(PlayDevice device, T item)? feedsBoth;

  /// How long connecting, a load and a going on have to answer: a television that slept takes 20 s to load.
  final Duration patience;

  final FutureOr<void> Function(T item, {Duration? start, required bool paused})
  _open;
  final FutureOr<DeviceLink<T>> Function(PlayDevice device, T item) _connect;

  /// One for every move: it keeps the tracks the person chose from one to the next.
  late final MoveEndpoint<T> _local;

  /// The item last opened in the player here; it stays that after a close.
  T? _here;

  /// The open that has not answered yet, and whether it was seen to get going.
  Object? _opening;
  bool _began = false;

  /// Completes as the person leaves: a [takeUp] still waiting gives up.
  Completer<void> _quit = Completer<void>();

  _Side<T>? _side;
  PlayMove<T>? _move;
  bool _moveIsHere = false;

  /// Completes as the move or the stop under way ends; null: none is.
  Completer<void>? _busy;
  Completer<void>? _cancelled;
  bool _cancelling = false;
  PlayDevice? _to;
  T? _toItem;
  String? _toTitle;
  Timer? _slow;
  bool _takingLong = false;
  bool _stopping = false;
  bool _leaving = false;
  Future<void>? _leftDevice;
  bool _disposed = false;

  /// Counts what the person asked for: one waiting for a move to end gives way to the next.
  int _asked = 0;

  /// What plays on a device; null: nothing does.
  PlayingOn<T>? get current => _side?.on;

  /// Whether a move or a stop is under way.
  bool get moving => _busy != null;

  /// Whether what is under way is a stop on the device.
  bool get stopping => _stopping;

  /// The device the move under way takes [movingItem] to; null: none does.
  PlayDevice? get movingTo => _to;

  /// The item on its way, to [movingTo] or to the player here; null: none is.
  T? get movingItem => _toItem;

  /// [movingItem]'s name, where the app gave one.
  String? get movingTitle => _toTitle;

  /// The move to [movingTo] has taken ten seconds: a device that slept is slow to start.
  bool get takingLong => _takingLong;

  /// Whether the place of [item]'s picture says where it is: it is on a device or on its way to one, and there is no
  /// picture of it here. While the player here has one, it stays.
  bool isElsewhere(T item) {
    final coming = _to != null && _toItem == item;
    if (!coming && current?.item != item) return false;
    if (_here != item) return true;
    return switch (_phaseHere()) {
      PlayerPhase.idle || PlayerPhase.failed => true,
      PlayerPhase.opening => !_pictureHere(),
      PlayerPhase.playing || PlayerPhase.paused || PlayerPhase.waiting => false,
      // Its last picture stays while it goes to a device; after, it plays on there.
      PlayerPhase.ended => !coming,
    };
  }

  /// Whether [cancel] would take now.
  bool get canCancel => _move?.canCancel ?? !(_cancelled?.isCompleted ?? true);

  /// Opens [item] on the player here, from [start], by the app's `open`, and answers as that has. Nothing is opened for
  /// one that plays on a device or is on its way to one, and for one that is here already. One the player here seems
  /// to have is asked about again a moment later, so that one stopped just before is opened.
  Future<void> openHere(T item, {Duration? start, bool paused = false}) async {
    bool away() => current?.item == item || (_to != null && _toItem == item);
    bool here() => _here == item && (_opening != null || _hasHere(item));
    if (away()) return;
    if (here()) {
      // What is heard of the player here before the phase's own listener may not have told of a stop yet.
      await null;
      if (_disposed || _here != item || away() || here()) return;
    }
    await _opens(item, () => _open(item, start: start, paused: paused));
  }

  /// Takes [item] to [device]. Where the player here has [item], from where it is there; where another device has it,
  /// from there; else from [start], null being its beginning, and the player here is left alone. A move under way is
  /// cancelled first, or waited for where it is too late for that.
  ///
  /// [replace]: the person has already agreed to replace what somebody else has on [device], as the list asks.
  /// Without it they are asked where the load finds the device in use ([ElsewhereLoad.inUse]).
  Future<void> playOn(
    PlayDevice device,
    T item, {
    String? title,
    Duration? start,
    bool replace = false,
  }) async {
    if (_disposed) throw StateError('PlayElsewhere is disposed');
    if (!_cancelling && _to?.id == device.id && _toItem == item) return;
    final press = ++_asked;
    while (_busy != null) {
      _cancelUnderWay();
      await _busy?.future;
      if (press != _asked || _disposed) return;
    }
    final from = _side;
    _begin(device: device, item: item, title: title);
    _timeSlowness();
    final cancelled = _cancelled = Completer<void>();
    final asked = Future<DeviceLink<T>>.sync(() => _connect(device, item));
    DeviceLink<T>? link;
    var failed = MoveReason.error;
    var both = true;
    try {
      link = await Future.any<DeviceLink<T>?>([
        asked,
        cancelled.future.then((_) => null),
      ]).timeout(patience);
      if (link != null && !cancelled.isCompleted && !_disposed) {
        both = feedsBoth?.call(device, item) ?? true;
      }
    } on TimeoutException {
      failed = MoveReason.noAnswer;
      cancelled.complete();
    } on Object {
      // Said by the result.
      link = null;
    }
    if (link == null || cancelled.isCompleted || _disposed) {
      // One that comes late, or was not wanted any more, is let go.
      _discard(asked);
      final gaveUp = cancelled.isCompleted && failed != MoveReason.noAnswer;
      _end(
        MoveResult(
          gaveUp || _disposed ? MoveOutcome.cancelled : MoveOutcome.failed,
          reasons: {if (!gaveUp) failed},
          sourceGoesOn: true,
        ),
        device,
      );
      return;
    }
    _cancelled = null;

    final to = _Side<T>(
      PlayingOn<T>._(device, item, title, link.player),
      link,
      _changed,
      _leftNow,
    );
    final sameDevice = from?.on.device.id == device.id;
    final again = from != null && from.on.item == item;
    // From one device to another, only what is still on the first is moved off it by the move.
    final switching = again && !sameDevice && stoppable(from.on);
    var mayGoOn = false;
    final MoveEndpoint<T> source;
    if (switching) {
      source = from.asSource(() => mayGoOn = true);
    } else if (_hasHere(item)) {
      // One that has ended here begins anew there.
      source = _phaseHere() == PlayerPhase.ended ? _placeOnly(null) : _local;
    } else if (again) {
      source = _placeOnly(endedThere(from.on) ? null : from.place);
    } else {
      source = _placeOnly(
        start == null ? null : PlaybackPlace(position: start),
      );
    }
    _side = to;
    final move = _watch(
      PlayMove<T>(here: source, there: to.endpoint, patience: patience),
      here: !switching,
    );
    to.agreed = replace;
    final result = await move.there(
      item,
      feedsBoth: both,
      // One who has said yes is not asked again.
      mayReplace: replace ? null : (over) => _mayReplace(device, over),
    );
    to.agreed = false;
    if (result.outcome != MoveOutcome.moved) {
      _side = from;
      to.dispose();
    } else if (from != null) {
      // One device is held at a time. On the same one, what was loaded has taken the place of what was there.
      if (sameDevice) {
        from.dispose();
      } else {
        if (mayGoOn) _tell(_stillThere, from.on.device);
        unawaited(_drop(from, stop: !switching));
      }
    }
    _end(result, device);
  }

  /// Holds what the app's host says it still has on [device], as after the app started anew: nothing is moved, started
  /// or stopped, and what is paused stays paused. Call it once the app knows, as after signing in. The device is held
  /// once its first state has come. False where a device is held or a move is under way, where [device] could not be
  /// connected to, says nothing in time, is gone or has nothing on it, and where [leave] came first.
  Future<bool> takeUp(PlayDevice device, T item, {String? title}) async {
    if (_disposed || moving || _side != null) return false;
    final quit = _quit;
    final asked = Future<DeviceLink<T>>.sync(() => _connect(device, item));
    DeviceLink<T>? link;
    var something = false;
    try {
      link = await Future.any<DeviceLink<T>?>([
        asked,
        quit.future.then((_) => null),
      ]).timeout(patience);
      if (link != null) {
        something = await _somethingOn(link.player, quit.future);
      }
    } on Object {
      // Answered by false.
    }
    if (link == null ||
        !something ||
        quit.isCompleted ||
        _disposed ||
        moving ||
        _side != null) {
      _discard(asked);
      return false;
    }
    _side = _Side<T>(
      PlayingOn<T>._(device, item, title, link.player),
      link,
      _changed,
      _leftNow,
    );
    _changed();
    return true;
  }

  /// Brings what plays elsewhere to the player here. Call it in the press itself: a browser gives sound to one.
  /// Where the device has nothing of ours that answers, it only plays here, from where it was.
  Future<void> playHere() async {
    final from = _side;
    if (from == null || moving) return;
    _asked++;
    final item = from.on.item;
    final onIt = stoppable(from.on);
    final ended = endedThere(from.on);
    var mayGoOn = false;
    final both = feedsBoth?.call(from.on.device, item) ?? true;
    _begin(item: item, title: from.on.title);
    final move = _watch(
      PlayMove<T>(
        here: _local,
        there: onIt
            ? from.asSource(() => mayGoOn = true)
            : _placeOnly(ended ? null : from.place),
        patience: patience,
      ),
      here: true,
    );
    final result = await move.back(item, feedsBoth: both);
    if (result.outcome == MoveOutcome.moved) {
      _side = null;
      if (mayGoOn) _tell(_stillThere, from.on.device);
      unawaited(_drop(from, stop: !onIt));
    }
    _end(result, from.on.device);
  }

  /// Ends it on the device and lets the device go. One that plays and does not confirm keeps its controls, to try
  /// again. Where nothing there is ours to stop, or it is over there, the device is let go whatever it answers.
  Future<void> stopThere() async {
    final from = _side;
    if (from == null || moving) return;
    _asked++;
    if (!stoppable(from.on)) {
      _side = null;
      unawaited(_drop(from));
      _changed();
      return;
    }
    _stopping = true;
    _begin();
    final stopped = await from.stopped();
    final answers =
        from.link.player.reported.value.presence == ElsewherePresence.present;
    if (stopped || !answers) {
      _side = null;
      from.dispose();
    }
    _end(stopped ? null : _stillThere, from.on.device);
  }

  /// For signing out: gives up a move, stops what is ours on the device and lets the device go. It answers once that is
  /// done or given up on, within a few seconds. Nothing is loaded for what was under way.
  Future<void> leave() async {
    if (_disposed) return;
    _asked++;
    _quit.complete();
    _quit = Completer<void>();
    final busy = _busy;
    if (busy != null) {
      // What the move still holds as it ends is stopped there.
      _leaving = true;
      _leftDevice = null;
      _cancelUnderWay();
      await busy.future.timeout(_stopWait, onTimeout: () {});
      await _leftDevice;
      return;
    }
    final from = _side;
    if (from == null) return;
    _side = null;
    _changed();
    await _drop(from);
  }

  /// The person thought better of it. False where nothing is under way, or the device may already be heard.
  bool cancel() {
    _asked++;
    return _cancelUnderWay();
  }

  /// Dispose it before the player here. A move under way is cancelled, and nothing is loaded after; a device that
  /// already plays goes on. [leave] stops that too.
  @override
  void dispose() {
    if (_disposed) return;
    _disposed = true;
    _asked++;
    _quit.complete();
    search.removeListener(_changed);
    _hereNow.removeListener(_hereChanged);
    _slow?.cancel();
    if (moving) {
      // Too late to cancel a move to a device: what arrives is stopped.
      if (!_cancelUnderWay() && _to != null) _leaving = true;
      if (_moveIsHere) _move?.dispose();
    } else {
      _side?.dispose();
    }
    super.dispose();
  }

  static const _stillThere = MoveResult(
    MoveOutcome.moved,
    reasons: {MoveReason.stillThere},
  );

  bool _leftNow() => _leaving || _disposed;

  /// Opens [item] here by [open], noted as what is here.
  Future<R> _opens<R>(T item, FutureOr<R> Function() open) async {
    _here = item;
    final opening = _opening = Object();
    _began = false;
    try {
      final answer = open();
      if (_phaseHere() == PlayerPhase.opening) _began = true;
      return await answer;
    } finally {
      if (identical(_opening, opening)) _opening = null;
    }
  }

  /// Waits for the first word of what a device has: false where it is gone or has nothing, or [quit] comes first.
  Future<bool> _somethingOn(ElsewherePlayer device, Future<void> quit) async {
    final said = Completer<bool>();
    void look() {
      final report = device.reported.value;
      // Nothing has come yet.
      if (said.isCompleted || identical(report, const ElsewhereState())) return;
      switch (report.presence) {
        case ElsewherePresence.away:
          break; // Says nothing of what is on it.
        case ElsewherePresence.gone:
          said.complete(false);
        case ElsewherePresence.present:
          said.complete(
            report.phase != PlayerPhase.idle || device.item != null,
          );
      }
    }

    device.reported.addListener(look);
    look();
    try {
      return await Future.any([said.future, quit.then((_) => false)])
          .timeout(patience);
    } finally {
      device.reported.removeListener(look);
    }
  }

  void _timeSlowness() => _slow = Timer(_slowAfter, () {
    _takingLong = true;
    _changed();
  });

  /// Asks the person, on a page of the app's, whether what somebody else has on [device] may be replaced; null:
  /// there is no page to ask on. The wait for their answer is not the device being slow.
  Future<bool?> _mayReplace(PlayDevice device, Future<void> over) async {
    _slow?.cancel();
    _takingLong = false;
    _changed();
    final yes = await askToReplace(this, device, over);
    if (yes == true) _timeSlowness();
    return yes;
  }

  bool _hasHere(T item) =>
      _here == item &&
      switch (_phaseHere()) {
        PlayerPhase.idle || PlayerPhase.failed => false,
        _ => true,
      };

  /// A side with a place and nothing to stop.
  MoveEndpoint<T> _placeOnly(PlaybackPlace? place) => MoveEndpoint<T>(
    place: () => place,
    load: (_, _) => const MoveLoad.paused(),
    goOn: (_, {required paused}) => null,
    stop: (_) => null,
  );

  /// Lets a device that is no longer held go, asking it to stop first where something of ours may be on it. One that
  /// does not answer may still be playing, and is said to be.
  Future<void> _drop(_Side<T> side, {bool stop = true}) async {
    Future<bool>? stopped;
    var quiet = false;
    if (stop) {
      if (oursThere(side.on)) {
        quiet = overThere(side.on);
        stopped = side.stopped();
      } else if (side.on.player.reported.value.presence ==
          ElsewherePresence.away) {
        _tell(_stillThere, side.on.device);
      }
    }
    side.dispose();
    if (stopped != null && !await stopped && !quiet) {
      _tell(_stillThere, side.on.device);
    }
  }

  void _discard(Future<DeviceLink<T>> link) => unawaited(
    link.then((unwanted) => unwanted.player.dispose(), onError: (_, _) {}),
  );

  void _tell(MoveResult result, PlayDevice device) {
    if (!_disposed) onMoved?.call(result, device);
  }

  bool _cancelUnderWay() {
    var taken = false;
    final move = _move;
    final cancelled = _cancelled;
    if (move != null) {
      taken = move.cancel();
    } else if (cancelled != null && !cancelled.isCompleted) {
      cancelled.complete();
      taken = true;
    }
    if (taken) _cancelling = true;
    return taken;
  }

  PlayMove<T> _watch(PlayMove<T> move, {required bool here}) {
    _move = move;
    _moveIsHere = here;
    move.stage.addListener(_changed);
    return move;
  }

  void _begin({PlayDevice? device, T? item, String? title}) {
    _busy = Completer<void>();
    _cancelling = false;
    _to = device;
    _toItem = item;
    _toTitle = title;
    _changed();
  }

  void _end(MoveResult? result, PlayDevice device) {
    _move?.stage.removeListener(_changed);
    _move = null;
    _moveIsHere = false;
    _cancelled = null;
    final busy = _busy!;
    _busy = null;
    _to = null;
    _toItem = null;
    _toTitle = null;
    _slow?.cancel();
    _takingLong = false;
    _stopping = false;
    final leaving = _leaving;
    _leaving = false;
    final side = _side;
    if (side != null && (leaving || _disposed)) {
      _side = null;
      if (leaving) {
        _leftDevice = _drop(side);
      } else {
        side.dispose();
      }
    }
    busy.complete();
    if (_disposed) return;
    notifyListeners();
    // One who left is not told of the move, only of a device that may still be playing.
    if (result != null && !leaving) _tell(result, device);
  }

  void _hereChanged() {
    if (_opening != null) {
      // One that got going and has nothing now was stopped: it may be opened again at once.
      switch (_phaseHere()) {
        case PlayerPhase.opening:
          _began = true;
        case PlayerPhase.idle || PlayerPhase.failed when _began:
          _opening = null;
        default:
      }
    }
    if (moving || _side != null) _changed();
  }

  void _changed() {
    if (!_disposed) notifyListeners();
  }
}
