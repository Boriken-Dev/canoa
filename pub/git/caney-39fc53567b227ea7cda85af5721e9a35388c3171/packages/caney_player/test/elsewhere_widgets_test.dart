@TestOn('vm')
library;

import 'dart:async';

import 'package:caney/caney.dart';
import 'package:caney/testing.dart';
import 'package:caney_player/caney_player.dart';
import 'package:caney_player/elsewhere_widgets.dart';
import 'package:caney_player/testing.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

const living = PlayDevice(
  id: 'living',
  name: 'Living room',
  model: 'Box 4',
  shape: PlayDeviceShape.television,
);
const kitchen = PlayDevice(
  id: 'kitchen',
  name: 'Kitchen',
  shape: PlayDeviceShape.speaker,
);
const den = PlayDevice(
  id: 'den',
  name: 'Den',
  shape: PlayDeviceShape.television,
  inUse: true,
);

const can = {PlayerAction.play, PlayerAction.pause};

PlayerWay way(String item) => PlayerWay(
  name: item,
  address: Uri.parse('https://example.org/$item'),
  packaging: Packaging.file,
);

class Rig {
  Rig({this.feedsBoth}) {
    addTearDown(dispose);
  }

  final bool Function(PlayDevice device, String item)? feedsBoth;

  /// What each link was made for: the device and the item.
  final connects = <String>[];

  /// Somebody else has the device at the load; [taken] stays so though they are to be replaced.
  bool used = false, taken = false;
  final here = StandInPlayer();
  final search = ValueNotifier(const DeviceSearch());
  final devices = <ScriptedElsewhere>[];
  final loads = <String>[];
  final stops = <String>[];
  final shown = <bool>[];
  final results = <MoveResult>[];
  final opened = <String>[];
  String? stopSays;

  /// A stop that waits for this.
  Completer<String?>? stopWaits;
  Completer<void>? connecting;

  late final PlayElsewhere<String> elsewhere = PlayElsewhere<String>(
    search: search,
    here: here,
    // As an app shows the item's page.
    onOpen: (item) {
      opened.add(item);
      unawaited(elsewhere.openHere(item));
    },
    open: (item, {start, required paused}) =>
        here.open([way(item)], start: start, paused: paused),
    connect: (device, item) async {
      connects.add('${device.id} $item');
      final tv = ScriptedElsewhere();
      devices.add(tv);
      await connecting?.future;
      return DeviceLink(
        player: tv.player,
        load: (item, place, {required replace}) {
          loads.add(
            '${device.id} $item ${place?.position}'
            '${replace ? ' replace' : ''}',
          );
          return taken || used && !replace
              ? const ElsewhereLoad.inUse()
              : const ElsewhereLoad.taken();
        },
        stop: (item) {
          stops.add('${device.id} $item');
          return stopWaits?.future ?? stopSays;
        },
      );
    },
    listShown: shown.add,
    feedsBoth: feedsBoth,
    onMoved: (result, device) => results.add(result),
  );

  ScriptedElsewhere get tv => devices.last;

  void playingHere({Duration at = const Duration(seconds: 5)}) {
    unawaited(elsewhere.openHere('film'));
    here
      ..show(const PlayerState(phase: PlayerPhase.playing, can: can))
      ..at(at);
  }

  void say(
    PlayerPhase phase, {
    String item = 'film',
    String? inHandsOf,
    ScriptedElsewhere? on,
  }) => (on ?? tv).show(
    ElsewhereState(
      phase: phase,
      item: item,
      position: const Duration(seconds: 5),
      length: const Duration(minutes: 90),
      can: can,
      inHandsOf: inHandsOf,
    ),
  );

  void dispose() {
    elsewhere.dispose();
    search.dispose();
  }
}

Widget app(
  Widget child, {
  String language = 'en',
  Steering steering = Steering.pointer,
}) => MaterialApp(
  builder: (context, child) => AppWordsScope(
    words: AppWords(language),
    child: ShellReachScope(
      reach: ShellReach(steering: steering),
      child: child!,
    ),
  ),
  home: Scaffold(body: child),
);

/// The button, the place of the picture and the bar, as a player's page and its frame have them.
Widget page(Rig rig, {String item = 'film'}) => Column(
  children: [
    ElsewhereButton(
      elsewhere: rig.elsewhere,
      item: item,
      title: 'The long film',
    ),
    Expanded(
      child: ElsewherePlace(
        elsewhere: rig.elsewhere,
        item: item,
        picture: const Text('poster'),
        builder: (context, away) => away ?? const Text('the picture here'),
      ),
    ),
    ElsewhereBar(elsewhere: rig.elsewhere),
  ],
);

/// A spinner turns for ever, so nothing here settles.
Future<void> turn(WidgetTester tester) async {
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 300));
}

/// Takes the film to the living room and has it play there.
Future<void> move(WidgetTester tester, Rig rig) async {
  unawaited(rig.elsewhere.playOn(living, 'film', title: 'The long film'));
  await tester.pump();
  rig.say(PlayerPhase.paused);
  await tester.pump();
  rig.say(PlayerPhase.playing);
  await tester.pump();
  rig.here.show(const PlayerState());
  await turn(tester);
}

final button = find.byType(ElsewhereButton<String>);

void main() {
  test('a player that is no AppPlayer goes there and back', () async {
    final did = <String>[];
    final phase = ValueNotifier(PlayerPhase.idle);
    final search = ValueNotifier(const DeviceSearch());
    final results = <MoveResult>[];
    late ScriptedElsewhere tv;
    final elsewhere = PlayElsewhere<String>.over(
      search: search,
      here: MoveEndpoint(
        place: () => const PlaybackPlace(position: Duration(seconds: 5)),
        load: (item, place) {
          did.add('load $item ${place?.position?.inSeconds}');
          phase.value = PlayerPhase.paused;
          return const MoveLoad.paused();
        },
        goOn: (item, {required paused}) {
          did.add('on $item');
          phase.value = PlayerPhase.playing;
          return null;
        },
        stop: (item) {
          did.add('stop $item');
          phase.value = PlayerPhase.idle;
          return null;
        },
      ),
      phase: phase,
      open: (item, {start, required paused}) {
        did.add('open $item');
        phase.value = PlayerPhase.playing;
      },
      onOpen: (_) {},
      connect: (device, item) => DeviceLink(
        player: (tv = ScriptedElsewhere()).player,
        load: (item, place, {required replace}) {
          did.add('there $item ${place?.position?.inSeconds}');
          return const ElsewhereLoad.taken();
        },
        stop: (_) => null,
      ),
      onMoved: (result, device) => results.add(result),
    );
    addTearDown(search.dispose);
    addTearDown(phase.dispose);
    addTearDown(elsewhere.dispose);
    void say(PlayerPhase phase) => tv.show(
      ElsewhereState(
        phase: phase,
        item: 'film',
        position: const Duration(seconds: 9),
        can: can,
      ),
    );

    await elsewhere.openHere('film');
    await elsewhere.openHere('film');
    expect(did, ['open film']);

    final there = elsewhere.playOn(living, 'film');
    await pumpEventQueue();
    say(PlayerPhase.paused);
    await pumpEventQueue();
    expect(elsewhere.isElsewhere('film'), isFalse);
    say(PlayerPhase.playing);
    await there;
    expect(did, ['open film', 'there film 5', 'stop film']);
    expect(elsewhere.isElsewhere('film'), isTrue);

    await elsewhere.playHere();
    expect(did.skip(3), ['load film 9', 'on film']);
    expect(elsewhere.current, isNull);
    expect(results.map((result) => result.outcome), [
      MoveOutcome.moved,
      MoveOutcome.moved,
    ]);
    // It is known to be here, though a move brought it.
    await elsewhere.openHere('film');
    expect(did, hasLength(5));
  });

  testWidgets('the button goes only where no device can be found at all', (
    tester,
  ) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig)));
    final there = find.byTooltip('Play on a device');
    expect(there, findsOneWidget);
    for (final devices in [
      [living],
      [living, kitchen],
      <PlayDevice>[],
    ]) {
      rig.search.value = DeviceSearch(devices: devices);
      await tester.pump();
      expect(there, findsOneWidget);
    }
    rig.search.value = const DeviceSearch.cannot(NoDevices.noNetwork());
    await tester.pump();
    expect(there, findsNothing);
  });

  testWidgets('it stays, marked, while a device is used', (tester) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig)));
    rig.playingHere();
    await move(tester, rig);
    rig.search.value = const DeviceSearch.cannot(NoDevices.noNetwork());
    await tester.pump();
    final there = find.descendant(
      of: button,
      matching: find.byTooltip('Playing on Living room'),
    );
    expect(there, findsOneWidget);
    expect(
      tester.getSemantics(there),
      isSemantics(isSelected: true, hasSelectedState: true),
    );
  });

  testWidgets('choosing a device moves the item: loads, stops here, plays', (
    tester,
  ) async {
    final rig = Rig();
    rig.search.value = const DeviceSearch(devices: [living]);
    await tester.pumpWidget(app(page(rig)));
    rig.playingHere();
    await tester.tap(button);
    await turn(tester);
    expect(rig.shown, [true]);
    await tester.tap(find.text('Living room'));
    await turn(tester);
    expect(rig.shown, [true, false]);
    expect(rig.loads, ['living film 0:00:05.000000']);
    // Until it has moved, what is here stays as it is, and the button and the bar say where it is going.
    expect(find.text('the picture here'), findsOneWidget);
    expect(
      find.descendant(
        of: button,
        matching: find.byTooltip('Starting on Living room…'),
      ),
      findsOneWidget,
    );
    // The bar says it, and so does a line over the picture.
    expect(find.text('Starting on Living room…'), findsNWidgets(2));
    rig.say(PlayerPhase.paused);
    await tester.pump();
    // Loaded and told to play: the player here plays on until the device does.
    expect(rig.elsewhere.moving, isTrue);
    expect(rig.tv.asked.single, isA<ElsewherePlay>());
    expect(rig.here.asked, isNot(contains('close')));
    expect(find.text('the picture here'), findsOneWidget);
    rig.say(PlayerPhase.playing);
    await tester.pump();
    expect(rig.here.asked, contains('close'));
    rig.here.show(const PlayerState());
    await turn(tester);
    expect(rig.results.single.outcome, MoveOutcome.moved);
    expect(rig.elsewhere.moving, isFalse);
    expect(find.text('poster'), findsOneWidget);
    expect(find.text('the picture here'), findsNothing);
    expect(find.text('Playing on Living room'), findsWidgets);
    expect(find.text('The long film'), findsOneWidget);
  });

  testWidgets('a press on the button while it moves offers to cancel', (
    tester,
  ) async {
    final rig = Rig();
    rig.connecting = Completer();
    await tester.pumpWidget(app(page(rig)));
    rig.playingHere();
    unawaited(rig.elsewhere.playOn(living, 'film'));
    await tester.pump();
    await tester.tap(button);
    await turn(tester);
    expect(rig.elsewhere.moving, isTrue);
    final list = find.byType(ShellDialog);
    expect(
      find.descendant(
        of: list,
        matching: find.text('Starting on Living room…'),
      ),
      findsOneWidget,
    );
    await tester.tap(
      find.descendant(
        of: list,
        matching: find.widgetWithText(FilledButton, 'Cancel'),
      ),
    );
    rig.connecting!.complete();
    await turn(tester);
    expect(rig.elsewhere.current, isNull);
    expect(rig.loads, isEmpty);
    expect(rig.results.single.outcome, MoveOutcome.cancelled);
    expect(find.text('the picture here'), findsOneWidget);
  });

  testWidgets('a long start says it may take a while, and the bar cancels it', (
    tester,
  ) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig)));
    // Nothing is open here: the picture's place says where the item is going, and is not left blank.
    unawaited(rig.elsewhere.playOn(living, 'film', title: 'The long film'));
    await tester.pump(const Duration(seconds: 1));
    const slow = 'Living room may take a while to wake.';
    expect(find.textContaining(slow), findsNothing);
    expect(find.text('the picture here'), findsNothing);
    expect(find.text('poster'), findsOneWidget);
    await tester.pump(const Duration(seconds: 9));
    expect(find.textContaining(slow), findsWidgets);
    expect(rig.elsewhere.moving, isTrue);
    await tester.tap(find.byTooltip('Cancel the move'));
    await turn(tester);
    expect(rig.elsewhere.moving, isFalse);
    expect(rig.elsewhere.current, isNull);
  });

  testWidgets('a slow device that has the item is no longer said to wake', (
    tester,
  ) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig)));
    unawaited(rig.elsewhere.playOn(living, 'film'));
    await tester.pump(const Duration(seconds: 11));
    const waking = 'Living room may take a while to wake.';
    const ready = 'Living room is getting it ready.';
    expect(find.textContaining(waking), findsWidgets);
    expect(find.textContaining(ready), findsNothing);
    rig.say(PlayerPhase.waiting);
    await tester.pump();
    expect(rig.elsewhere.moving, isTrue);
    expect(find.textContaining(waking), findsNothing);
    expect(find.textContaining(ready), findsWidgets);
    await tester.tap(find.byTooltip('Cancel the move'));
    await turn(tester);
  });

  testWidgets('Cancel is offered until the device plays, and here plays on', (
    tester,
  ) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig)));
    rig.playingHere();
    unawaited(rig.elsewhere.playOn(living, 'film'));
    await tester.pump();
    rig.say(PlayerPhase.paused);
    await tester.pump();
    expect(rig.elsewhere.moving, isTrue);
    expect(rig.elsewhere.canCancel, isTrue);
    await tester.tap(find.byTooltip('Cancel the move'));
    await turn(tester);
    expect(rig.results.single.outcome, MoveOutcome.cancelled);
    expect(rig.results.single.sourceGoesOn, isTrue);
    expect(rig.here.asked, isNot(contains('close')));
    expect(rig.elsewhere.current, isNull);
  });

  testWidgets('the picture place offers to cancel, with a picture or without', (
    tester,
  ) async {
    final cancel = find.descendant(
      of: find.byType(ElsewherePlace<String>),
      matching: find.widgetWithText(TextButton, 'Cancel the move'),
    );
    for (final playing in [true, false]) {
      final rig = Rig();
      await tester.pumpWidget(app(page(rig)));
      if (playing) rig.playingHere();
      await tester.pump();
      expect(cancel, findsNothing);
      unawaited(rig.elsewhere.playOn(living, 'film'));
      await turn(tester);
      expect(
        find.text('the picture here'),
        playing ? findsOneWidget : findsNothing,
      );
      // A second press of the one that began the move is not one here.
      await tester.pump(const Duration(milliseconds: 600));
      await tester.tap(cancel);
      await turn(tester);
      expect(rig.results.single.outcome, MoveOutcome.cancelled);
      expect(rig.elsewhere.moving, isFalse);
      expect(cancel, findsNothing);
      await tester.pumpWidget(const SizedBox());
    }
  });

  testWidgets('Cancel is not offered once the move cannot take it', (
    tester,
  ) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig)));
    rig.playingHere();
    await move(tester, rig);
    unawaited(rig.elsewhere.playHere());
    await tester.pump();
    // The device is stopped and here was told to play: there is no going back without a gap.
    expect(rig.stops, ['living film']);
    expect(rig.elsewhere.moving, isTrue);
    expect(rig.elsewhere.canCancel, isFalse);
    expect(rig.elsewhere.cancel(), isFalse);
    final cancel = find.ancestor(
      of: find.byTooltip('Cancel the move'),
      matching: find.byType(ToolButton),
    );
    expect(tester.widget<ToolButton>(cancel).onPressed, isNull);
    rig.here.show(const PlayerState(phase: PlayerPhase.playing, can: can));
    await turn(tester);
    expect(rig.elsewhere.moving, isFalse);
  });

  testWidgets('where here stops first, its place says where the item goes', (
    tester,
  ) async {
    final rig = Rig(feedsBoth: (_, _) => false);
    await tester.pumpWidget(app(page(rig)));
    rig.playingHere();
    unawaited(rig.elsewhere.playOn(living, 'film'));
    await tester.pump();
    expect(rig.here.asked, contains('close'));
    rig.here.show(const PlayerState());
    await tester.pump();
    expect(find.text('the picture here'), findsNothing);
    expect(
      find.descendant(
        of: find.byType(ElsewherePlace<String>),
        matching: find.text('Starting on Living room…'),
      ),
      findsOneWidget,
    );
    // Given up: what was stopped for the move is opened again.
    expect(rig.elsewhere.cancel(), isTrue);
    await tester.pump();
    rig.here.show(const PlayerState(phase: PlayerPhase.playing, can: can));
    await turn(tester);
    expect(rig.elsewhere.moving, isFalse);
    expect(rig.here.asked, contains(startsWith('open film')));
    expect(find.text('the picture here'), findsOneWidget);
  });

  testWidgets('a row that comes moves no row, and one that goes stays', (
    tester,
  ) async {
    final rig = Rig();
    rig.search.value = const DeviceSearch(looking: true);
    await tester.pumpWidget(app(page(rig)));
    await tester.tap(button);
    await turn(tester);
    expect(find.text('Looking for devices…'), findsOneWidget);
    rig.search.value = const DeviceSearch(looking: true, devices: [living]);
    await turn(tester);
    final at = tester.getTopLeft(find.text('Living room'));
    expect(find.text('Box 4 · Television'), findsOneWidget);
    rig.search.value = const DeviceSearch(devices: [den, kitchen, living]);
    await turn(tester);
    expect(tester.getTopLeft(find.text('Living room')), at);
    expect(find.text('In use'), findsOneWidget);
    final kitchenAt = tester.getTopLeft(find.text('Kitchen'));
    rig.search.value = const DeviceSearch(devices: [kitchen]);
    await turn(tester);
    expect(tester.getTopLeft(find.text('Kitchen')), kitchenAt);
    expect(find.text('Gone'), findsNWidgets(2));
    await tester.tap(find.text('Living room'));
    await turn(tester);
    expect(rig.devices, isEmpty);
    rig.search.value = const DeviceSearch.cannot(NoDevices.notAllowed());
    await turn(tester);
    expect(find.text('Looking for devices is not allowed'), findsOneWidget);
  });

  testWidgets('nothing found is said, and the host words for why', (
    tester,
  ) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig)));
    await tester.tap(button);
    await turn(tester);
    expect(find.text('No devices found'), findsOneWidget);
    rig.search.value = const DeviceSearch.cannot(
      NoDevices.because('The server has no network of this kind.'),
    );
    await turn(tester);
    expect(
      find.text('The server has no network of this kind.'),
      findsOneWidget,
    );
  });

  testWidgets('a device somebody uses asks before it is replaced', (
    tester,
  ) async {
    final rig = Rig();
    rig.search.value = const DeviceSearch(devices: [den]);
    await tester.pumpWidget(app(page(rig)));
    await tester.tap(button);
    await turn(tester);
    await tester.tap(find.text('Den'));
    await turn(tester);
    const asked = 'Somebody is watching on Den. Play this instead?';
    expect(find.text(asked), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await turn(tester);
    expect(find.text(asked), findsNothing);
    expect(rig.devices, isEmpty);
    await tester.tap(find.text('Den'));
    await turn(tester);
    // The button takes no press in its first half second.
    await tester.pump(const Duration(milliseconds: 600));
    await tester.tap(find.text('Play this instead'));
    await turn(tester);
    expect(find.text('Play on a device'), findsNothing);
    expect(rig.devices, hasLength(1));
    rig.elsewhere.cancel();
    await turn(tester);
  });

  testWidgets('the one in use is first, with Play here and Stop there', (
    tester,
  ) async {
    final rig = Rig();
    rig.search.value = const DeviceSearch(devices: [kitchen, living]);
    await tester.pumpWidget(app(page(rig)));
    rig.playingHere();
    await move(tester, rig);
    await tester.tap(button);
    await turn(tester);
    expect(
      tester.getTopLeft(find.text('Living room')).dy,
      lessThan(tester.getTopLeft(find.text('Kitchen')).dy),
    );
    expect(find.text('Living room'), findsOneWidget);
    final list = find.byType(ShellDialog);
    final playHere = find.descendant(
      of: list,
      matching: find.text('Play here'),
    );
    expect(playHere, findsOneWidget);
    await tester.tap(
      find.descendant(of: list, matching: find.text('Stop there')),
    );
    await turn(tester);
    expect(rig.stops, ['living film']);
    expect(rig.elsewhere.current, isNull);
    expect(find.text('the picture here'), findsOneWidget);
  });

  testWidgets('Play here moves it back and lets the device go', (tester) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig)));
    rig.playingHere();
    await move(tester, rig);
    rig.here.asked.clear();
    await tester.tap(find.widgetWithText(FilledButton, 'Play here'));
    await tester.pump();
    expect(rig.here.asked.first, startsWith('open film start 0:00:05'));
    // The picture here is not shown before there is one.
    expect(find.text('poster'), findsOneWidget);
    rig.here.show(const PlayerState(phase: PlayerPhase.paused, can: can));
    await turn(tester);
    expect(rig.stops, ['living film']);
    rig.here.show(const PlayerState(phase: PlayerPhase.playing, can: can));
    await turn(tester);
    expect(rig.elsewhere.current, isNull);
    expect(find.text('the picture here'), findsOneWidget);
    expect(rig.results.last.outcome, MoveOutcome.moved);
  });

  testWidgets('what the device does is said in the picture place', (
    tester,
  ) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig)));
    rig.playingHere();
    await move(tester, rig);
    Finder place(String words) => find.descendant(
      of: find.byType(ElsewherePlace<String>),
      matching: find.text(words),
    );
    rig.say(PlayerPhase.waiting);
    await turn(tester);
    expect(place('Living room is loading…'), findsOneWidget);
    rig.say(PlayerPhase.paused);
    await turn(tester);
    expect(place('Paused on Living room'), findsOneWidget);
    rig.say(PlayerPhase.ended);
    await turn(tester);
    expect(place('It has ended on Living room'), findsOneWidget);
    rig.tv.show(const ElsewhereState.away('timed out'));
    await turn(tester);
    expect(
      place('Living room is not answering. Trying again…'),
      findsOneWidget,
    );
    rig.tv.show(const ElsewhereState.gone('It was switched off.'));
    await turn(tester);
    expect(place('Living room is no longer connected'), findsOneWidget);
    expect(place('It was switched off.'), findsOneWidget);
    expect(place('Stop there'), findsNothing);
    await tester.tap(find.widgetWithText(TextButton, 'Close'));
    await turn(tester);
    expect(rig.elsewhere.current, isNull);
    expect(rig.stops, isEmpty);
  });

  testWidgets("in somebody else's hands nothing of theirs is stopped", (
    tester,
  ) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig)));
    rig.playingHere();
    await move(tester, rig);
    rig.say(PlayerPhase.playing, inHandsOf: 'Sam');
    await turn(tester);
    expect(find.text('Sam is using Living room now'), findsWidgets);
    expect(find.byTooltip('Stop on Living room'), findsNothing);
    expect(find.byTooltip('Pause'), findsNothing);
    rig.say(PlayerPhase.playing, item: 'theirs');
    await turn(tester);
    expect(find.text('Somebody else is using Living room now'), findsWidgets);
    rig.here.asked.clear();
    await tester.tap(find.widgetWithText(FilledButton, 'Play here'));
    await turn(tester);
    // Where it has come to since the device last said, a little past five seconds.
    expect(rig.here.asked.first, startsWith('open film start 0:00:05'));
    rig.here.show(const PlayerState(phase: PlayerPhase.playing, can: can));
    await turn(tester);
    expect(rig.stops, isEmpty);
    expect(rig.elsewhere.current, isNull);
  });

  testWidgets('the bar: play, pause, stop, and back to the player', (
    tester,
  ) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig)));
    expect(tester.getSize(find.byType(ElsewhereBar<String>)).height, 0);
    rig.playingHere();
    await move(tester, rig);
    await tester.tap(find.text('The long film'));
    expect(rig.opened, ['film']);
    await tester.tap(find.byTooltip('Pause'));
    await tester.pump(const Duration(milliseconds: 300));
    expect(rig.tv.asked.last, isA<ElsewherePause>());
    rig.say(PlayerPhase.paused);
    await turn(tester);
    expect(find.byTooltip('Play'), findsOneWidget);
    rig.stopSays = 'busy';
    await tester.tap(find.byTooltip('Stop on Living room'));
    await turn(tester);
    expect(rig.results.last.reasons, {MoveReason.stillThere});
    expect(rig.elsewhere.current, isNotNull);
    rig.stopSays = null;
    await tester.tap(find.byTooltip('Stop on Living room'));
    await turn(tester);
    expect(rig.elsewhere.current, isNull);
    expect(tester.getSize(find.byType(ElsewhereBar<String>)).height, 0);
  });

  testWidgets('a page of another item keeps its own picture', (tester) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig, item: 'other')));
    rig.playingHere();
    await move(tester, rig);
    expect(find.text('the picture here'), findsOneWidget);
    expect(find.text('The long film'), findsOneWidget);
    await tester.tap(button);
    await turn(tester);
    await tester.tap(find.text('Play this there'));
    await turn(tester);
    expect(rig.devices, hasLength(2));
    rig.say(PlayerPhase.paused, item: 'other');
    await tester.pump();
    rig.say(PlayerPhase.playing, item: 'other');
    await turn(tester);
    expect(rig.elsewhere.current?.item, 'other');
    // The same device now has the other item: nothing is stopped by name.
    expect(rig.stops, isEmpty);
  });

  testWidgets('the words are Spanish in a Spanish app', (tester) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig), language: 'es'));
    await tester.tap(find.byTooltip('Reproducir en un dispositivo'));
    await turn(tester);
    expect(find.text('Reproducir en un dispositivo'), findsOneWidget);
    expect(find.text('No se encontraron dispositivos'), findsOneWidget);
  });

  testWidgets('a remote walks the list, and a row that comes takes no focus', (
    tester,
  ) async {
    final rig = Rig();
    rig.search.value = const DeviceSearch(looking: true, devices: [living]);
    await tester.pumpWidget(app(page(rig), steering: Steering.arrows));
    rig.playingHere();
    await move(tester, rig);
    unawaited(
      showPlayDevices(tester.element(button), rig.elsewhere, item: 'film'),
    );
    await turn(tester);
    rig.search.value = const DeviceSearch(devices: [living, kitchen, den]);
    await turn(tester);
    final walk = await walkWithArrows((key) async {
      await tester.sendKeyEvent(key);
      await turn(tester);
    });
    expect(walk.missed, isEmpty);
    expect(walk.traps, isEmpty);
    expect(walk.lost, isEmpty);
    for (final words in ['Play here', 'Stop there', 'Kitchen', 'Den']) {
      expect(walk.reached.join('\n'), contains(words));
    }
    final had = FocusManager.instance.primaryFocus;
    rig.search.value = const DeviceSearch(
      devices: [
        living,
        kitchen,
        den,
        PlayDevice(id: 'attic', name: 'Attic'),
      ],
    );
    await turn(tester);
    expect(FocusManager.instance.primaryFocus, same(had));
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await turn(tester);
    expect(find.text('Play on a device'), findsNothing);
  });

  /// Has the newest device load and play [item].
  Future<void> arrives(
    WidgetTester tester,
    Rig rig, {
    String item = 'film',
  }) async {
    await tester.pump();
    rig.say(PlayerPhase.paused, item: item);
    await tester.pump();
    rig.say(PlayerPhase.playing, item: item);
    await turn(tester);
  }

  for (final (how, state) in [
    ('gone', const ElsewhereState.gone('It was switched off.')),
    ('not answering', const ElsewhereState.away('timed out')),
  ]) {
    testWidgets('a device that is $how keeps the film from nowhere', (
      tester,
    ) async {
      final rig = Rig();
      await tester.pumpWidget(app(page(rig)));
      rig.playingHere();
      await move(tester, rig);
      rig.tv.show(state);
      rig.stopWaits = Completer();
      unawaited(rig.elsewhere.playOn(kitchen, 'film'));
      await arrives(tester, rig);
      await tester.pump(const Duration(seconds: 3));
      expect(rig.elsewhere.moving, isFalse);
      expect(rig.elsewhere.current?.device, kitchen);
      expect(rig.stops, isEmpty);
      expect(rig.loads.last, startsWith('kitchen film 0:00:05'));
    });

    testWidgets('Play here from a device that is $how asks it for nothing', (
      tester,
    ) async {
      final rig = Rig();
      await tester.pumpWidget(app(page(rig)));
      rig.playingHere();
      await move(tester, rig);
      rig.tv.show(state);
      rig.stopWaits = Completer();
      await turn(tester);
      await tester.tap(find.widgetWithText(FilledButton, 'Play here'));
      await tester.pump();
      rig.here.show(const PlayerState(phase: PlayerPhase.paused, can: can));
      await tester.pump();
      rig.here.show(const PlayerState(phase: PlayerPhase.playing, can: can));
      await turn(tester);
      expect(rig.stops, isEmpty);
      expect(rig.elsewhere.moving, isFalse);
      expect(rig.elsewhere.current, isNull);
    });
  }

  for (final (whose, item, who) in [
    ('has our item in hand', 'film', 'Sam'),
    ('has put on its own', 'theirs', null),
  ]) {
    testWidgets('where somebody else $whose, the film moves and theirs stays', (
      tester,
    ) async {
      final rig = Rig();
      await tester.pumpWidget(app(page(rig)));
      rig.playingHere();
      await move(tester, rig);
      rig.say(PlayerPhase.playing, item: item, inHandsOf: who);
      await turn(tester);
      unawaited(rig.elsewhere.playOn(kitchen, 'film'));
      await arrives(tester, rig);
      expect(rig.stops, isEmpty);
      expect(rig.elsewhere.current?.device, kitchen);
      expect(rig.loads.last, startsWith('kitchen film 0:00:05'));
    });
  }

  testWidgets('Cancel closes the list, and the slow notice moves no row', (
    tester,
  ) async {
    final rig = Rig();
    rig.search.value = const DeviceSearch(devices: [living, kitchen]);
    await tester.pumpWidget(app(page(rig)));
    rig.connecting = Completer();
    unawaited(rig.elsewhere.playOn(living, 'film'));
    await tester.pump();
    await tester.tap(button);
    await turn(tester);
    final list = find.byType(ShellDialog);
    final cancel = find.descendant(
      of: list,
      matching: find.widgetWithText(FilledButton, 'Cancel'),
    );
    final at = tester.getTopLeft(find.text('Kitchen'));
    final cancelAt = tester.getTopLeft(cancel);
    await tester.pump(const Duration(seconds: 11));
    expect(rig.elsewhere.takingLong, isTrue);
    expect(tester.getTopLeft(find.text('Kitchen')), at);
    expect(tester.getTopLeft(cancel), cancelAt);
    await tester.tap(cancel);
    await turn(tester);
    expect(list, findsNothing);
    rig.connecting!.complete();
    await turn(tester);
  });

  testWidgets('an item the player here has not goes from its beginning', (
    tester,
  ) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig, item: 'other')));
    rig.playingHere();
    rig.here.asked.clear();
    unawaited(rig.elsewhere.playOn(living, 'other'));
    await arrives(tester, rig, item: 'other');
    expect(rig.loads, ['living other null']);
    expect(rig.here.asked, isEmpty);
    expect(rig.elsewhere.current?.item, 'other');
  });

  testWidgets('what is opened here during the wait is left alone', (
    tester,
  ) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig)));
    rig.playingHere();
    unawaited(rig.elsewhere.playOn(living, 'film'));
    await tester.pump();
    unawaited(rig.elsewhere.openHere('second'));
    await tester.pump();
    rig.here.asked.clear();
    await arrives(tester, rig);
    expect(rig.here.asked, isEmpty);
    expect(rig.elsewhere.current?.item, 'film');
  });

  testWidgets('Play here on the page of another item opens its page', (
    tester,
  ) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig, item: 'other')));
    rig.playingHere();
    await move(tester, rig);
    await tester.tap(button);
    await turn(tester);
    await tester.tap(find.text('Play here'));
    await tester.pump();
    expect(rig.opened, ['film']);
    rig.here.show(const PlayerState(phase: PlayerPhase.paused, can: can));
    await tester.pump();
    rig.here.show(const PlayerState(phase: PlayerPhase.playing, can: can));
    await turn(tester);
  });

  testWidgets('what the host still has is taken up once it says what it has', (
    tester,
  ) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig)));
    final taken = rig.elsewhere.takeUp(living, 'film', title: 'The long film');
    await tester.pump();
    expect(rig.elsewhere.current, isNull);
    rig.say(PlayerPhase.paused);
    await turn(tester);
    expect(await taken, isTrue);
    expect(rig.elsewhere.moving, isFalse);
    expect(rig.elsewhere.current?.device, living);
    expect(find.text('Paused on Living room'), findsWidgets);
    expect(find.text('poster'), findsOneWidget);
    expect(rig.tv.asked, isEmpty);
    expect(rig.loads, isEmpty);
    expect(rig.stops, isEmpty);
    expect(rig.results, isEmpty);
    // Its place is known from that first state.
    await tester.tap(find.widgetWithText(FilledButton, 'Play here'));
    await tester.pump();
    expect(rig.here.asked.first, startsWith('open film start 0:00:05'));
    rig.here.show(const PlayerState(phase: PlayerPhase.paused, can: can));
    await tester.pump();
    rig.here.show(const PlayerState(phase: PlayerPhase.playing, can: can));
    await turn(tester);
  });

  testWidgets('a device with nothing on it, or left first, is not taken up', (
    tester,
  ) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig)));
    var taken = rig.elsewhere.takeUp(living, 'film');
    await tester.pump();
    rig.tv.show(const ElsewhereState(order: 1));
    await tester.pump();
    expect(await taken, isFalse);
    expect(rig.elsewhere.current, isNull);
    taken = rig.elsewhere.takeUp(living, 'film');
    await tester.pump();
    await rig.elsewhere.leave();
    expect(await taken, isFalse);
    expect(rig.elsewhere.current, isNull);
  });

  for (final phase in [
    PlayerPhase.ended,
    PlayerPhase.idle,
    PlayerPhase.failed,
  ]) {
    testWidgets('$phase there reads Close, and goes whatever is answered', (
      tester,
    ) async {
      final rig = Rig();
      await tester.pumpWidget(app(page(rig)));
      rig.playingHere();
      await move(tester, rig);
      rig.say(phase);
      rig.stopSays = 'nothing of that is on';
      await turn(tester);
      expect(find.text('Stop there'), findsNothing);
      expect(find.byTooltip('Stop on Living room'), findsNothing);
      await tester.tap(find.widgetWithText(TextButton, 'Close'));
      await turn(tester);
      expect(rig.elsewhere.current, isNull);
      expect(rig.results.last.reasons, isNot(contains(MoveReason.stillThere)));
    });
  }

  testWidgets('a press on another device during a move goes there instead', (
    tester,
  ) async {
    final rig = Rig();
    rig.search.value = const DeviceSearch(devices: [living, kitchen]);
    await tester.pumpWidget(app(page(rig)));
    rig.playingHere();
    unawaited(rig.elsewhere.playOn(living, 'film'));
    await tester.pump();
    await tester.tap(button);
    await turn(tester);
    await tester.tap(find.text('Kitchen'));
    await arrives(tester, rig);
    expect(rig.elsewhere.current?.device, kitchen);
    expect(rig.elsewhere.moving, isFalse);
    expect(rig.stops, ['living film']);
  });

  testWidgets('the same item again on its device is loaded and not stopped', (
    tester,
  ) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig)));
    rig.playingHere();
    await move(tester, rig);
    rig.say(PlayerPhase.ended);
    await turn(tester);
    await tester.tap(button);
    await turn(tester);
    await tester.tap(find.text('Play this there'));
    await arrives(tester, rig);
    expect(rig.elsewhere.current?.item, 'film');
    // Over there, so from its beginning.
    expect(rig.loads.last, 'living film null');
    expect(rig.stops, isEmpty);
  });

  testWidgets('leaving stops what plays there and lets the device go', (
    tester,
  ) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig)));
    rig.playingHere();
    await move(tester, rig);
    rig.stopWaits = Completer();
    var left = false;
    unawaited(rig.elsewhere.leave().then((_) => left = true));
    await tester.pump();
    expect(rig.stops, ['living film']);
    expect(rig.elsewhere.current, isNull);
    expect(left, isFalse);
    await tester.pump(const Duration(seconds: 3));
    expect(left, isTrue);
    expect(rig.results.last.reasons, {MoveReason.stillThere});
  });

  for (final how in ['leave', 'dispose']) {
    testWidgets('$how during a move lets nothing begin there', (tester) async {
      final rig = Rig(feedsBoth: (_, _) => false);
      await tester.pumpWidget(app(page(rig)));
      rig.playingHere();
      unawaited(rig.elsewhere.playOn(living, 'film'));
      await tester.pump();
      rig.here.show(const PlayerState());
      await tester.pump();
      rig.here.asked.clear();
      if (how == 'leave') {
        unawaited(rig.elsewhere.leave());
      } else {
        await tester.pumpWidget(const SizedBox());
        rig.elsewhere.dispose();
      }
      await tester.pump(const Duration(seconds: 3));
      // What was loading is stopped, and nothing is opened again here.
      expect(rig.stops, ['living film']);
      expect(rig.here.asked, isEmpty);
    });
  }

  testWidgets('a row says what a press on it would end', (tester) async {
    final rig = Rig();
    rig.search.value = const DeviceSearch(devices: [living, kitchen]);
    await tester.pumpWidget(app(page(rig, item: 'other')));
    rig.playingHere();
    await move(tester, rig);
    await tester.tap(button);
    await turn(tester);
    expect(
      find.textContaining('Stops “The long film” on Living room'),
      findsOneWidget,
    );
  });

  testWidgets('with no network the button goes; what can be set right stays', (
    tester,
  ) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig)));
    for (final why in [const NoDevices.off(), const NoDevices.notAllowed()]) {
      rig.search.value = DeviceSearch.cannot(why);
      await tester.pump();
      expect(find.byTooltip('Play on a device'), findsOneWidget);
    }
    rig.search.value = const DeviceSearch.cannot(NoDevices.noNetwork());
    await tester.pump();
    expect(find.byTooltip('Play on a device'), findsNothing);
  });

  testWidgets('a remote gets the buttons of the picture place back', (
    tester,
  ) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig), steering: Steering.arrows));
    rig.playingHere();
    await move(tester, rig);
    // A move back that fails: here does not play.
    final press = find.widgetWithText(FilledButton, 'Play here');
    Focus.of(tester.element(find.text('Play here'))).requestFocus();
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.select);
    await tester.pump();
    expect(press, findsNothing);
    rig.here.show(const PlayerState(phase: PlayerPhase.failed));
    // The device loads it again.
    await arrives(tester, rig);
    await turn(tester);
    expect(press, findsOneWidget);
    expect(Focus.of(tester.element(find.text('Play here'))).hasFocus, isTrue);
  });

  // The wait for a device is long: what the first one has changes during it.
  testWidgets('gone quiet in the wait, the first device is asked nothing', (
    tester,
  ) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig)));
    rig.playingHere();
    await move(tester, rig);
    final first = rig.tv;
    unawaited(rig.elsewhere.playOn(kitchen, 'film'));
    await tester.pump();
    first.show(const ElsewhereState.away('timed out'));
    rig.stopWaits = Completer();
    await arrives(tester, rig);
    await tester.pump(const Duration(seconds: 3));
    expect(rig.stops, isEmpty);
    expect(rig.elsewhere.current?.device, kitchen);
    // It may still be playing there, and that is said of it.
    expect(rig.results.map((result) => result.reasons), [
      isEmpty,
      {MoveReason.stillThere},
      isEmpty,
    ]);
  });

  testWidgets('taken in the wait, the first device is left alone', (
    tester,
  ) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig)));
    rig.playingHere();
    await move(tester, rig);
    final first = rig.tv;
    unawaited(rig.elsewhere.playOn(kitchen, 'film'));
    await tester.pump();
    rig.say(PlayerPhase.playing, inHandsOf: 'Sam', on: first);
    await arrives(tester, rig);
    expect(rig.stops, isEmpty);
    expect(rig.elsewhere.current?.device, kitchen);
  });

  testWidgets('a cancel in the wait still stops the device being loaded', (
    tester,
  ) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig)));
    rig.playingHere();
    await move(tester, rig);
    unawaited(rig.elsewhere.playOn(kitchen, 'film'));
    await tester.pump();
    // It says what it had before: that is still to be stopped.
    rig.say(PlayerPhase.playing, item: 'theirs');
    expect(rig.elsewhere.cancel(), isTrue);
    await tester.pump(const Duration(seconds: 3));
    expect(rig.stops, ['kitchen film']);
    expect(rig.elsewhere.current?.device, living);
  });

  testWidgets('what is here, or on a device, is not opened again', (
    tester,
  ) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig)));
    rig.playingHere();
    await tester.pump();
    rig.here.asked.clear();
    await rig.elsewhere.openHere('film');
    expect(rig.here.asked, isEmpty);
    await move(tester, rig);
    rig.here.asked.clear();
    await rig.elsewhere.openHere('film');
    expect(rig.here.asked, isEmpty);
    // Stopped there, the player here is empty: it is opened again.
    await rig.elsewhere.stopThere();
    unawaited(rig.elsewhere.openHere('film'));
    await tester.pump();
    expect(rig.here.asked, [startsWith('open film')]);
  });

  testWidgets('a press on the bar during a move touches nothing here', (
    tester,
  ) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig)));
    rig.playingHere();
    unawaited(rig.elsewhere.playOn(living, 'film', title: 'The long film'));
    await tester.pump();
    rig.here.asked.clear();
    await tester.tap(find.text('The long film'));
    await tester.pump();
    expect(rig.opened, ['film']);
    expect(rig.here.asked, isEmpty);
    rig.elsewhere.cancel();
    await turn(tester);
  });

  testWidgets('an item that ended here goes from its beginning', (
    tester,
  ) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig)));
    rig.playingHere();
    rig.here.show(const PlayerState(phase: PlayerPhase.ended, can: can));
    unawaited(rig.elsewhere.playOn(living, 'film'));
    await arrives(tester, rig);
    expect(rig.loads, ['living film null']);
  });

  testWidgets('the list keeps its top row when a first move fails', (
    tester,
  ) async {
    final rig = Rig();
    rig.search.value = const DeviceSearch(devices: [living, kitchen]);
    await tester.pumpWidget(app(page(rig)));
    rig.connecting = Completer();
    unawaited(rig.elsewhere.playOn(living, 'film'));
    await tester.pump();
    await tester.tap(button);
    await turn(tester);
    final at = tester.getTopLeft(find.text('Kitchen'));
    rig.connecting!.completeError(StateError('no answer'));
    await turn(tester);
    expect(rig.elsewhere.moving, isFalse);
    expect(rig.elsewhere.current, isNull);
    expect(find.text('Living room'), findsOneWidget);
    expect(tester.getTopLeft(find.text('Kitchen')), at);
  });

  testWidgets('no row moves when the film ends there with the list open', (
    tester,
  ) async {
    final rig = Rig();
    rig.search.value = const DeviceSearch(devices: [living, kitchen]);
    await tester.pumpWidget(app(page(rig, item: 'other')));
    rig.playingHere();
    await move(tester, rig);
    await tester.tap(button);
    await turn(tester);
    final stops = find.textContaining('Stops “The long film”');
    expect(stops, findsOneWidget);
    final at = tester.getTopLeft(find.textContaining('Kitchen').last);
    final below = tester.getSize(find.byType(ShellDialog));
    rig.say(PlayerPhase.ended);
    await turn(tester);
    expect(stops, findsNothing);
    expect(tester.getTopLeft(find.textContaining('Kitchen').last), at);
    expect(tester.getSize(find.byType(ShellDialog)), below);
  });

  testWidgets('taken up while it plays here, its picture stays here', (
    tester,
  ) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig)));
    rig.playingHere();
    unawaited(rig.elsewhere.takeUp(living, 'film'));
    await tester.pump();
    rig.say(PlayerPhase.playing);
    await turn(tester);
    expect(rig.elsewhere.current?.device, living);
    expect(rig.elsewhere.isElsewhere('film'), isFalse);
    expect(find.text('the picture here'), findsOneWidget);
    // Ended here, it still plays there: its place says so.
    rig.here.show(const PlayerState(phase: PlayerPhase.ended, can: can));
    await turn(tester);
    expect(find.text('the picture here'), findsNothing);
    rig.here.show(const PlayerState(phase: PlayerPhase.paused, can: can));
    await turn(tester);
    expect(find.text('the picture here'), findsOneWidget);
    rig.here.show(const PlayerState());
    await turn(tester);
    expect(find.text('the picture here'), findsNothing);
  });

  testWidgets('an opening item with its picture there is not elsewhere', (
    tester,
  ) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig)));
    unawaited(rig.elsewhere.openHere('film'));
    rig.here.show(const PlayerState(phase: PlayerPhase.opening, can: can));
    unawaited(rig.elsewhere.takeUp(living, 'film'));
    await tester.pump();
    rig.say(PlayerPhase.playing);
    await turn(tester);
    expect(rig.elsewhere.isElsewhere('film'), isTrue);
    rig.here.pictured(true);
    await turn(tester);
    expect(rig.elsewhere.isElsewhere('film'), isFalse);
    expect(find.text('the picture here'), findsOneWidget);
  });

  testWidgets('stopped and chosen again in one turn, it is opened again', (
    tester,
  ) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig)));
    rig.playingHere();
    await tester.pump();
    rig.here.asked.clear();
    // As a player that tells of its stop a little later.
    unawaited(rig.here.close());
    unawaited(rig.elsewhere.openHere('film'));
    rig.here.show(const PlayerState());
    await tester.pump(const Duration(milliseconds: 1));
    expect(rig.here.asked, ['close', startsWith('open film')]);
  });

  testWidgets('after a move by a remote, Down and Up come to Play here', (
    tester,
  ) async {
    final rig = Rig();
    rig.search.value = const DeviceSearch(devices: [living]);
    await tester.pumpWidget(
      app(
        Column(
          children: [
            // At the end of the top bar, nearer to the second button.
            Align(
              alignment: AlignmentDirectional.centerEnd,
              child: ElsewhereButton(elsewhere: rig.elsewhere, item: 'film'),
            ),
            Expanded(
              child: ElsewherePlace(
                elsewhere: rig.elsewhere,
                item: 'film',
                builder: (context, away) => away ?? const Text('here'),
              ),
            ),
            // Below, in line with the second button.
            Align(
              alignment: const Alignment(.2, 0),
              child: TextButton(onPressed: () {}, child: const Text('More')),
            ),
          ],
        ),
        steering: Steering.arrows,
      ),
    );
    // Held over a frame, as a key is while the focus moves.
    Future<void> press(LogicalKeyboardKey key) async {
      await tester.sendKeyDownEvent(key);
      await turn(tester);
      await tester.sendKeyUpEvent(key);
      await turn(tester);
    }

    bool on(Finder button) => Focus.of(tester.element(button)).hasPrimaryFocus;

    rig.playingHere();
    Focus.of(tester.element(find.byIcon(Icons.connected_tv_outlined)))
        .requestFocus();
    await tester.pump();
    await press(LogicalKeyboardKey.select);
    await press(LogicalKeyboardKey.select);
    rig.say(PlayerPhase.paused);
    await tester.pump();
    rig.say(PlayerPhase.playing);
    await tester.pump();
    rig.here.show(const PlayerState());
    await turn(tester);
    Focus.of(tester.element(find.byIcon(Icons.connected_tv))).requestFocus();
    await tester.pump();
    await press(LogicalKeyboardKey.arrowDown);
    expect(on(find.text('Play here')), isTrue);
    // Within them the arrows go as they say.
    await press(LogicalKeyboardKey.arrowRight);
    expect(on(find.text('Stop there')), isTrue);
    // And from below.
    await press(LogicalKeyboardKey.arrowDown);
    expect(on(find.text('More')), isTrue);
    await press(LogicalKeyboardKey.arrowUp);
    expect(on(find.text('Play here')), isTrue);
  });

  const asksWatching =
      'Somebody is watching on Living room. Play this instead?';
  const five = '0:00:05.000000';

  /// The person presses "Play this instead", which takes no press at first.
  Future<void> replaces(WidgetTester tester) async {
    await tester.pump(const Duration(milliseconds: 600));
    await tester.tap(find.text('Play this instead'));
    await turn(tester);
  }

  testWidgets('found in use at the load, it is asked and loaded over', (
    tester,
  ) async {
    final rig = Rig()..used = true;
    await tester.pumpWidget(app(page(rig)));
    rig.playingHere();
    unawaited(rig.elsewhere.playOn(living, 'film'));
    await turn(tester);
    expect(find.text(asksWatching), findsOneWidget);
    // The wait for an answer is not the device's to be slow in.
    await tester.pump(const Duration(seconds: 40));
    expect(rig.elsewhere.takingLong, isFalse);
    expect(rig.elsewhere.moving, isTrue);
    expect(rig.here.asked, isNot(contains('close')));
    await replaces(tester);
    expect(find.text(asksWatching), findsNothing);
    expect(rig.loads, ['living film $five', 'living film $five replace']);
    await arrives(tester, rig);
    expect(rig.elsewhere.current?.device, living);
    expect(rig.results.single.outcome, MoveOutcome.moved);
  });

  testWidgets('a no to it cancels the move, and here plays on', (tester) async {
    final rig = Rig()..used = true;
    await tester.pumpWidget(app(page(rig)));
    rig.playingHere();
    unawaited(rig.elsewhere.playOn(living, 'film'));
    await turn(tester);
    await tester.tap(find.text('Cancel'));
    await turn(tester);
    expect(find.text(asksWatching), findsNothing);
    expect(rig.results.single.outcome, MoveOutcome.cancelled);
    expect(rig.results.single.sourceGoesOn, isTrue);
    expect(rig.elsewhere.current, isNull);
    expect(rig.loads, ['living film $five']);
    expect(rig.stops, isEmpty);
    expect(rig.here.asked, isNot(contains('close')));
  });

  testWidgets('a cancel takes the question away', (tester) async {
    final rig = Rig()..used = true;
    await tester.pumpWidget(app(page(rig)));
    unawaited(rig.elsewhere.playOn(living, 'film'));
    await turn(tester);
    expect(find.text(asksWatching), findsOneWidget);
    expect(rig.elsewhere.cancel(), isTrue);
    await turn(tester);
    expect(find.text(asksWatching), findsNothing);
    expect(rig.elsewhere.moving, isFalse);
  });

  testWidgets('still in use after a yes, it is a refusal', (tester) async {
    final rig = Rig()..taken = true;
    await tester.pumpWidget(app(page(rig)));
    unawaited(rig.elsewhere.playOn(living, 'film'));
    await turn(tester);
    await replaces(tester);
    expect(find.text(asksWatching), findsNothing);
    expect(rig.results.single.outcome, MoveOutcome.failed);
    expect(rig.results.single.reasons, {MoveReason.inUse});
    expect(rig.stops, isEmpty);
    // One who has said yes already is not asked again.
    unawaited(rig.elsewhere.playOn(living, 'film', replace: true));
    await turn(tester);
    expect(find.text(asksWatching), findsNothing);
    expect(rig.results.last.reasons, {MoveReason.inUse});
  });

  testWidgets('with no page to ask on it is a refusal, and says why', (
    tester,
  ) async {
    final rig = Rig()..used = true;
    await tester.pumpWidget(app(const SizedBox()));
    unawaited(rig.elsewhere.playOn(living, 'film'));
    await turn(tester);
    expect(find.text(asksWatching), findsNothing);
    final result = rig.results.single;
    expect(result.outcome, MoveOutcome.failed);
    expect(result.reasons, {MoveReason.inUse});
    expect(
      moveMessage(AppWords('en'), result, device: 'The TV')?.text,
      startsWith('Somebody else is using The TV, so it was not moved.'),
    );
    expect(
      moveMessage(AppWords('es'), result, device: 'The TV')?.text,
      startsWith('Otra persona está usando The TV'),
    );
  });

  testWidgets('what the list asked about is loaded over at once', (
    tester,
  ) async {
    final rig = Rig()..used = true;
    rig.search.value = const DeviceSearch(devices: [den]);
    await tester.pumpWidget(app(page(rig)));
    await tester.tap(button);
    await turn(tester);
    await tester.tap(find.text('Den'));
    await turn(tester);
    await replaces(tester);
    expect(rig.loads, ['den film null replace']);
    expect(find.textContaining('Play this instead?'), findsNothing);
    rig.elsewhere.cancel();
    await turn(tester);
  });

  testWidgets('a link is made with the item it is for', (tester) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig)));
    rig.playingHere();
    await move(tester, rig);
    await rig.elsewhere.stopThere();
    unawaited(rig.elsewhere.takeUp(kitchen, 'other'));
    await tester.pump();
    rig.say(PlayerPhase.playing, item: 'other');
    await turn(tester);
    expect(rig.connects, ['living film', 'kitchen other']);
  });

  testWidgets('whether both are fed is asked as each move begins', (
    tester,
  ) async {
    final asked = <String>[];
    var one = true;
    final rig = Rig(
      feedsBoth: (device, item) {
        asked.add('${device.id} $item');
        return !one;
      },
    );
    await tester.pumpWidget(app(page(rig)));
    rig.playingHere();
    unawaited(rig.elsewhere.playOn(living, 'film'));
    await tester.pump();
    // One at a time: here stops before the device is asked.
    expect(rig.here.asked, contains('close'));
    expect(asked, ['living film']);
    rig.here.show(const PlayerState());
    await arrives(tester, rig);
    rig.here.asked.clear();
    rig.stopWaits = Completer();
    unawaited(rig.elsewhere.playHere());
    expect(asked, ['living film', 'living film']);
    await tester.pump();
    // And back: the device stops before here opens.
    expect(rig.stops, ['living film']);
    expect(rig.here.asked.where((a) => a.startsWith('open')), isEmpty);
    rig.stopWaits!.complete(null);
    await turn(tester);
    rig.here.show(const PlayerState(phase: PlayerPhase.playing, can: can));
    await turn(tester);
    // Asked anew at the next move, which feeds both: here plays on as the device loads.
    one = false;
    rig.here.asked.clear();
    unawaited(rig.elsewhere.playOn(kitchen, 'film'));
    await tester.pump();
    expect(asked.last, 'kitchen film');
    expect(rig.here.asked, isNot(contains('close')));
    rig.elsewhere.cancel();
    await turn(tester);
  });

  testWidgets('stopped while opening, it is opened again at once', (
    tester,
  ) async {
    final rig = Rig();
    await tester.pumpWidget(app(page(rig)));
    unawaited(rig.elsewhere.openHere('film'));
    rig.here
      ..show(const PlayerState(phase: PlayerPhase.opening))
      ..show(const PlayerState());
    unawaited(rig.elsewhere.openHere('film'));
    expect(rig.here.asked.where((a) => a.startsWith('open')), hasLength(2));
    await tester.pump();
  });

  testWidgets('the button takes the size and colour of those beside it', (
    tester,
  ) async {
    final rig = Rig();
    const white = Color(0xffffffff);
    Future<void> shown({double? size, double? iconSize, Color? color}) =>
        tester.pumpWidget(
          app(
            Center(
              child: ElsewhereButton(
                elsewhere: rig.elsewhere,
                item: 'film',
                size: size,
                iconSize: iconSize,
                color: color,
              ),
            ),
          ),
        );
    IconThemeData drawn() =>
        IconTheme.of(tester.element(find.byIcon(Icons.connected_tv_outlined)));

    await shown(size: 48, iconSize: 28, color: white);
    await tester.pumpAndSettle();
    expect(tester.getSize(find.byType(IconButton)), const Size.square(48));
    expect(drawn().size, 28);
    expect(drawn().color, white);
    // An icon too large for it makes it grow.
    await shown(size: 20, iconSize: 60);
    await tester.pumpAndSettle();
    expect(tester.getSize(find.byType(IconButton)), const Size.square(64));
  });

  group('what a move came to, in words', () {
    final words = AppWords('en');
    String? said(
      MoveOutcome outcome, {
      Set<MoveReason> reasons = const {},
      String? detail,
      bool goesOn = true,
    }) => moveMessage(
      words,
      MoveResult(
        outcome,
        reasons: reasons,
        detail: detail,
        sourceGoesOn: goesOn,
      ),
      device: 'The TV',
    )?.text;

    test('nothing where there is nothing to say', () {
      expect(said(MoveOutcome.moved, goesOn: false), isNull);
      expect(said(MoveOutcome.cancelled), isNull);
    });

    test('every reason', () {
      expect(
        said(MoveOutcome.moved, reasons: {MoveReason.stillThere}),
        'The TV may still be playing.',
      );
      expect(
        said(MoveOutcome.moved, reasons: {MoveReason.atNewest}),
        'It plays live: it could not go on from where it was.',
      );
      expect(
        said(
          MoveOutcome.failed,
          reasons: {MoveReason.noAnswer, MoveReason.stillThere},
          goesOn: false,
        ),
        'No answer in time, so it was not moved. The TV may still be playing. '
        'Playback may have stopped.',
      );
      expect(
        said(
          MoveOutcome.failed,
          reasons: {MoveReason.refused},
          detail: 'it cannot play this',
        ),
        'It could not be moved: it cannot play this',
      );
      expect(
        said(
          MoveOutcome.failed,
          reasons: {MoveReason.anotherItem},
          goesOn: false,
        ),
        'The TV has something else on. It was left alone.',
      );
      expect(
        said(MoveOutcome.failed, reasons: {MoveReason.error}),
        'Something went wrong, so it was not moved.',
      );
      expect(said(MoveOutcome.busy), 'It is already moving.');
    });

    test('a silent start comes with the way to hear it', () {
      var heard = 0;
      final message = moveMessage(
        words,
        const MoveResult(MoveOutcome.moved, reasons: {MoveReason.silenced}),
        device: 'The TV',
        hear: () => heard++,
      )!;
      expect(message.text, 'It plays without sound.');
      expect(message.action!.label, 'Turn the sound on');
      final notices = ShellNotices();
      addTearDown(notices.dispose);
      message.showIn(notices);
      expect(notices.durationOf(notices.current!), isNull);
      notices.current!.action!.onPressed();
      expect(heard, 1);
    });
  });
}
