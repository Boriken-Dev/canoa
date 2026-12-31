# caney_player: what a person sees of playing elsewhere

`package:caney_player/elsewhere_widgets.dart`: the button, the list of devices, what stands in the picture's place, a bar, and the
sentence for what a move came to. It is over `ElsewherePlayer` and `PlayMove` ([ELSEWHERE.md](ELSEWHERE.md)), and a player that does
not import it brings none of it. It knows no protocol, maker or address: the app finds devices and talks to them.

## The smallest app

`host` is the app's own: the devices it finds, and what it says to one.

```dart
import 'dart:async';

import 'package:caney/caney.dart';
import 'package:caney_player/caney_player.dart';
import 'package:caney_player/elsewhere_widgets.dart';
import 'package:material_ui/material_ui.dart';

final player = AppPlayer();
final notices = ShellNotices();

final PlayElsewhere<String> elsewhere = PlayElsewhere<String>(   // one, beside the player; both outlive the pages
  search: host.devices,                                     // ValueListenable<DeviceSearch>
  here: player,
  // What `openHere` and a move open the player here with. The app itself calls `openHere`, never this.
  open: (film, {start, required paused}) => player.open(host.ways(film), start: start, paused: paused),
  onOpen: show,                                             // the bar, and "Play here" on another film's page
  connect: (device, film) => DeviceLink(
    // `states` gives the current one to each new listener; `inHandsOf` is null while the session is this person's own.
    player: ElsewherePlayer(states: host.states(device.id), take: (command) => host.take(device.id, command)),
    // ElsewhereLoad.taken(), .refused(why), or .inUse() where somebody else has it and `replace` is false.
    load: (film, place, {required replace}) => host.load(device.id, film, place, replace: replace),
    stop: (film) => host.stop(device.id, film),                   // null, or why not; null for a device that is gone
  ),
  onMoved: (result, device) => moveMessage(AppWords('en'), result, device: device.name, hear: player.hear)?.showIn(notices),
);

// The app goes to a film's page. `openHere` leaves alone what is here already, or plays on a device.
void show(String film) => unawaited(elsewhere.openHere(film));

void main() {
  // Once the app knows what the host still has on a device, as after signing in: nothing is started or stopped.
  host.signIn().then((had) {
    for (final (device, film) in had) { unawaited(elsewhere.takeUp(device, film)); }
  });
  WindowsHost.run(MaterialApp(
    home: ShellFrame(
      layout: ShellLayout(),
      notices: notices,
      dock: ElsewhereBar(elsewhere: elsewhere),
      sections: [AppSection(id: 'film', label: 'Film', icon: Icons.movie, main: page)],
    ),
  ));
}

Widget page(BuildContext context) => Column(children: [
  Expanded(child: ElsewherePlace(
    elsewhere: elsewhere,
    item: 'one',
    builder: (context, away) => away ?? PictureSurface(host: player.host),
  )),
  TextButton(onPressed: () => show('one'), child: const Text('The film')),
  ElsewhereButton(elsewhere: elsewhere, item: 'one', title: 'The film'),
]);
```

The list comes with the button. **The player here is opened through `openHere` only**, never `player.open`: that is how a move knows
what is here, and how a film that plays on a device is not opened here as well. After "Stop there" the player here is empty:
`openHere` opens the item again, as a press on the film does, or the app shows a Play of its own over the empty picture.

**Another player than `AppPlayer`**, one over the system's own say: `PlayElsewhere.over`. Its `MoveEndpoint` says where the item
stands (`place`), loads it paused there (`load`), goes on (`goOn`), ends it (`stop`), and with `silenced` whether it lost its
sound; see `ELSEWHERE.md`. `phase` is what it does now, told as it changes: `idle` or `failed` once it has nothing, `opening` while
it has no picture yet. A move loads by the endpoint and `openHere` opens by `open`; both note what is here, so the app still opens
it through `openHere` only.

## Devices and the search

```dart
enum PlayDeviceShape { television, speaker, screen, group, other }
final class PlayDevice {                       // == by all
  const PlayDevice({required String id, required String name, String? model,
      PlayDeviceShape shape = PlayDeviceShape.other, bool inUse = false});   // inUse: somebody has it; false also if not known
}
final class NoDevices {                        // why none can be found, == by value
  const NoDevices.noNetwork();
  const NoDevices.notAllowed();
  const NoDevices.off();
  const NoDevices.because(String words);       // the host's own, shown as written, made one line
}
final class DeviceSearch {
  const DeviceSearch({bool looking = false, List<PlayDevice> devices = const []});
  const DeviceSearch.cannot(NoDevices why);
}
```

The app gives a `ValueListenable<DeviceSearch>`; nothing is polled.

## `PlayElsewhere`

```dart
class PlayElsewhere<T extends Object> extends ChangeNotifier {   // T: the app's own id of an item, compared by ==
  PlayElsewhere({
    required ValueListenable<DeviceSearch> search,
    required AppPlayer here,
    required FutureOr<PlayerWay?> Function(T item, {Duration? start, required bool paused}) open,   // as MoveEndpoint.player's;
                                               // for openHere and the moves to call, not the app
    required FutureOr<DeviceLink<T>> Function(PlayDevice device, T item) connect,   // a new link for this device and item
    required void Function(T item) onOpen,     // show the player's page of an item
    void Function(bool shown)? listShown,      // the list opened or closed: search only then, if you like
    void Function(MoveResult result, PlayDevice device)? onMoved,
    bool Function(PlayDevice device, T item)? feedsBoth,   // PlayMove's, asked as each move begins; null: true
    Duration patience = const Duration(seconds: 30),   // to connect, to load, to go on
  });
  PlayElsewhere.over({                         // a player of the app's own, that is no AppPlayer
    required MoveEndpoint<T> here,             // what a move does with it
    required ValueListenable<PlayerPhase> phase,
    required FutureOr<void> Function(T item, {Duration? start, required bool paused}) open,   // for openHere alone
    ...                                        // search, connect, onOpen and the rest as above
  });
  PlayingOn<T>? get current;                   // what is on a device
  bool get moving;                             // a move or a stop is under way
  bool get stopping;                           // it is a stop
  bool get canCancel;
  PlayDevice? get movingTo;   T? get movingItem;   String? get movingTitle;   // what is on its way, and where
  bool get takingLong;                         // that move has taken 10 s
  bool isElsewhere(T item);                    // its picture's place says where it is, not the player here
  Future<void> openHere(T item, {Duration? start, bool paused = false});   // the one way the app opens the player here
  Future<void> playOn(PlayDevice device, T item, {String? title, Duration? start, bool replace = false});
  Future<bool> takeUp(PlayDevice device, T item, {String? title});   // hold what the host still has there
  Future<void> playHere();                     // call it in the press itself
  Future<void> stopThere();
  Future<void> leave();                        // signing out
  bool cancel();                               // false where it is too late, as PlayMove.cancel's
  void dispose();                              // before the player here
}
final class DeviceLink<T> {
  const DeviceLink({required ElsewherePlayer player,          // a new one each time; PlayElsewhere disposes it
      required FutureOr<ElsewhereLoad> Function(T item, PlaybackPlace? place, {required bool replace}) load,
      required FutureOr<String?> Function(T item) stop});     // ends that item there and no other; null, or why not
}
final class PlayingOn<T> { PlayDevice device; T item; String? title; ElsewherePlayer player; bool get inOtherHands; }
```

**What goes where** (`playOn`):

- The player here has the item (`openHere`): from where it is there, and the player here plays on until the device does. One
  that has ended here goes from its beginning.
- A device has it: from there; on the same device it is loaded again, from the beginning where it had ended.
- Neither: from `start`, or its beginning. The player here is left alone.
- A move under way is cancelled first, or waited for where it is too late to cancel.
- One device is held at a time. What another item leaves behind on the first one is stopped; the list says so before the press.

**Whether both are fed** (`feedsBoth`). Asked as a move to a device or back begins, for the device of the move and the item. It
answers at once, since `playHere` has to act in the press: what takes longer to know is learned in `connect`, which is told the item.

**A device somebody else has.** The list asks before it replaces one it knows to be in use (`PlayDevice.inUse`), and the load is
then asked with `replace` true. Where somebody began only afterwards, or `playOn` was called by the app without asking, `load`
answers `ElsewhereLoad.inUse()`. The person is asked in the list's words, on a page that has a button, a picture's place or a bar
of this `PlayElsewhere`, or that the list was opened from. Yes loads again with `replace` true; no cancels the move and the player
here goes on. With no such page it fails with `MoveReason.inUse`, which `moveMessage` says. `replace: true` on `playOn` is for an
app that has asked for itself.

**Which of the two.** `isElsewhere(item)` is true only where there is no picture of the item here. So one that plays here while a
device holds it too (`takeUp`) shows its picture, and an item that ended here and plays on there shows where it is.

**`openHere` after a stop.** One the player here seems to have is looked at again a moment later, so that an item stopped and
chosen again in one go is opened. One stopped while it was still opening is opened at once.

**What is left alone.** A device that does not answer, is gone, or has something in somebody else's hands (the host names who has
it, or it has another item) has nothing to stop: moving on, "Play here" and "Close" only take the place it had. This is looked at
again as a move comes to stop the first device, which may be long after the press. One that does not answer may still be playing,
and `onMoved` is told `stillThere`. Nothing takes an item back by itself.

**Over there** (ended, failed or stopped on the device): the stop button reads "Close" and lets the device go whatever `stop`
answers. A device that plays and does not confirm a stop keeps its controls.

**After a restart.** Once the app knows what its host still has on a device (after signing in, say), it gives each to `takeUp`.
The first whose state comes is held, and paused stays paused. It answers false, and holds nothing, for a device that says nothing
within `patience`, is gone, or is idle with no item, and where `leave` came first. Without it a person cannot reach what they
started, and is asked about "somebody" who is them.

**Signing out.** `await elsewhere.leave()` while the app can still talk to the device: it cancels a move, stops what is this
person's there and lets the device go, within a few seconds. Nothing is loaded after it. `dispose` cancels a move too, and leaves a
device that already plays going.

**Rules for the app:**

- The player here is opened through `openHere` only.
- A device's `states` give the current one to each new listener and outlive a lost link: after a stream ends it says "Trying
  again" for ever.
- `inHandsOf` is null while the session is the person's own.
- `stop` answers null for a device that is gone.
- `PlayDevice.inUse` false also covers "not known": then nobody is asked before a device is replaced.
- Do not pause the player here while `moving`, as an app does that goes to the background: the pause goes to the device, and a
  phone laid down during the wait brings the film there paused.

## The pieces

```dart
class ElsewhereButton<T extends Object> extends StatelessWidget {
  const ElsewhereButton({required PlayElsewhere<T> elsewhere, required T item, String? title, Duration? start,
      double? size, double? iconSize, Color? color, FocusNode? focusNode, bool autofocus = false});   // as ToolButton's
}
Future<void> showPlayDevices<T extends Object>(BuildContext context, PlayElsewhere<T> elsewhere,
    {required T item, String? title, Duration? start});
class ElsewherePlace<T extends Object> extends StatelessWidget {
  const ElsewherePlace({required PlayElsewhere<T> elsewhere, required T item, Widget? picture,
      required Widget Function(BuildContext context, Widget? away) builder});   // away null: show the picture here
}
class ElsewhereBar<T extends Object> extends StatelessWidget {
  const ElsewhereBar({required PlayElsewhere<T> elsewhere});
}
```

- **The button** is there unless there is no network to look in (`NoDevices.noNetwork`) and no device is used: devices that come
  and go do not move it. It is marked while playing elsewhere. A press opens the list, which also says why nothing can be found.
  While a move is under way it shows a spinner and says "Starting on NAME".
- **The list** is a sheet on a phone and a dialog elsewhere (`showShellDialog`), of one height, so that nothing moves under a press.
  The one in use is first, with "Play here" and "Stop there", and "Play this there" on a page of another item or once it is over.
  Each other row then says what a press on it would stop. A device that goes away keeps its row, faint, while the list is open,
  and so does the top one where a move fails: no row moves up. A device somebody else is using asks before it is replaced. While a move is under way the top row says where to, with "Cancel",
  which closes the list; a press on another device cancels and goes there.
- **The picture's place** says where the item is once it is on a device: `picture`, what the device does, "Play here" and "Stop
  there". While it moves, a picture the player here has stays, with a line over it that says where to, also where a page fills the
  window. Where there is none, the place says "Starting on NAME". `picture` is the item's poster, an `AppPicture`. In a
  `PictureFrame` give `away` as `ground` with a null `picture`, so that a remote reaches its buttons; it begins at "Play here".
  Up and Down that come to the two buttons from outside come to "Play here", wherever they came from.
- **A slow device.** After 10 s of a move to it the button, the bar and the list add that it may take a while to wake, and once
  the device reports the item as waiting or paused, that it is getting it ready. No time is promised.
- **Cancel** is offered only while the move still takes it (`PlayMove.canCancel`): going there until the device plays.
- **The bar** takes no room while there is nothing on a device or on its way: title, device, play or pause and stop, or "Cancel the
  move" during one. A press on it calls `onOpen`. Put it in `ShellFrame.dock`, which lies above a phone's bottom bar.
- Play, pause and what else is offered go by the device's `PlayerState.can`. None of the pieces has a volume control.

## What a move came to

```dart
MoveMessage? moveMessage(AppWords words, MoveResult result, {required String device, VoidCallback? hear});
final class MoveMessage { final String text; final NoticeKind kind; final NoticeAction? action; void showIn(ShellNotices notices); }
```

Null where there is nothing to add to what is on the screen. `hear` is `AppPlayer.hear`: with it, a result that is `silenced`
offers "Turn the sound on", and that notice stays until it is pressed. `words` is `appearance.words`, `context.words`, or an
`AppWords` of the app's language.

## Words and looks

Every word is under `elsewhere.` in caney's words, in English and Spanish; a pack of the app's replaces any of them. Colours are the
`LookTokens`' and the `ShellLook`'s. See the gallery (`tool/gallery`, "Elsewhere") for each state with a scripted device.

## Not there

A volume slider, a queue, pages of photos, and a second device at the same time.

In a test: `ScriptedElsewhere` and `StandInPlayer` of `testing.dart`. A spinner turns while a move is under way, so pump by time
rather than `pumpAndSettle`.
