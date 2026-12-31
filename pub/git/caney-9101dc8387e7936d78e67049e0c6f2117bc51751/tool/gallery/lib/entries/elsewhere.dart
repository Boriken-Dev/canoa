import 'dart:async';
import 'dart:math' as math;

import 'package:caney/caney.dart';
import 'package:caney_player/caney_player.dart';
import 'package:caney_player/elsewhere_widgets.dart';
// Its stand-ins play nothing: here they take the place of an engine and of a device.
import 'package:caney_player/testing.dart';
import 'package:material_ui/material_ui.dart';

import '../entry.dart';

const elsewhereEntries = [
  GalleryEntry(
    'elsewhere',
    'Playing on another device',
    widgets: {'ElsewhereButton', 'ElsewherePlace', 'ElsewhereBar'},
    builder: elsewhere,
    size: Size(640, 560),
    padded: false,
  ),
  GalleryEntry(
    'elsewhere_moved',
    'What a move came to',
    widgets: {},
    builder: elsewhereMoved,
    size: Size(520, 420),
  ),
];

//> elsewhere
/// A film's page and its frame's bar, with a device that the example scripts in place of a real one. Choose what the
/// device does, and what a search finds; the button opens the list.
Widget elsewhere(BuildContext context) => const _Elsewhere();

const _living = PlayDevice(
  id: 'living',
  name: 'Living room',
  model: 'Box 4',
  shape: PlayDeviceShape.television,
);
const _den = PlayDevice(
  id: 'den',
  name: 'Den',
  shape: PlayDeviceShape.television,
  inUse: true,
);
const _kitchen = PlayDevice(
  id: 'kitchen',
  name: 'Kitchen',
  shape: PlayDeviceShape.speaker,
);

/// What the device does.
enum _Does {
  nothing('Nothing there'),
  starting('On its way'),
  playing('Playing'),
  paused('Paused'),
  loading('Loading'),
  away('Not answering'),
  gone('Over'),
  theirs("Somebody else's");

  const _Does(this.label);
  final String label;
}

enum _Finds {
  devices('Devices', DeviceSearch(devices: [_living, _den, _kitchen])),
  looking('Looking', DeviceSearch(looking: true)),
  none('None', DeviceSearch()),
  notAllowed('Not allowed', DeviceSearch.cannot(NoDevices.notAllowed()));

  const _Finds(this.label, this.search);
  final String label;
  final DeviceSearch search;
}

class _Elsewhere extends StatefulWidget {
  const _Elsewhere();

  @override
  State<_Elsewhere> createState() => _ElsewhereState();
}

class _ElsewhereState extends State<_Elsewhere> {
  var _does = _Does.playing;
  var _finds = _Finds.devices;
  final _search = ValueNotifier(_Finds.devices.search);

  @override
  void dispose() {
    _search.dispose();
    super.dispose();
  }

  Widget _choice<T extends Enum>(
    String label,
    List<T> values,
    T chosen,
    String Function(T value) name,
    ValueChanged<T> choose,
  ) => SegmentedChoice(
    label: label,
    compact: true,
    options: [
      for (final value in values)
        SegmentOption(value: value, label: name(value)),
    ],
    selected: chosen,
    onChanged: choose,
  );

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, room) => SingleChildScrollView(
      child: SizedBox(
        height: math.max(room.maxHeight, 460),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.all(8),
              child: Wrap(
                spacing: 8,
                runSpacing: 8,
                children: [
                  _choice(
                    'The device',
                    _Does.values,
                    _does,
                    (value) => value.label,
                    (value) => setState(() => _does = value),
                  ),
                  _choice(
                    'The search',
                    _Finds.values,
                    _finds,
                    (value) => value.label,
                    (value) => setState(() {
                      _finds = value;
                      _search.value = value.search;
                    }),
                  ),
                ],
              ),
            ),
            // Begun anew for each choice: a device that is gone does not come back.
            Expanded(
              child: _Film(key: ValueKey(_does), does: _does, search: _search),
            ),
          ],
        ),
      ),
    ),
  );
}

class _Film extends StatefulWidget {
  const _Film({super.key, required this.does, required this.search});

  final _Does does;
  final ValueNotifier<DeviceSearch> search;

  @override
  State<_Film> createState() => _FilmState();
}

class _FilmState extends State<_Film> {
  final _player = StandInPlayer();
  ScriptedElsewhere? _device;

  late final _elsewhere = PlayElsewhere<String>(
    search: widget.search,
    here: _player,
    // In an app, this shows the film's page.
    onOpen: (film) {},
    // An app opens the item's ways here; the stand-in only says that it plays.
    open: (film, {start, required paused}) async {
      final way = PlayerWay(
        name: film,
        address: Uri.https('example.com', film),
        packaging: Packaging.file,
      );
      final opened = await _player.open([way], start: start, paused: paused);
      _player.show(
        PlayerState(phase: paused ? PlayerPhase.paused : PlayerPhase.playing),
      );
      return opened;
    },
    // An app makes these over its own protocol.
    connect: (device, film) {
      final scripted = _device = ScriptedElsewhere();
      scripted.take = (command) {
        if (command is ElsewherePause) _say(PlayerPhase.paused);
        if (command is ElsewherePlay) _say(PlayerPhase.playing);
        return true;
      };
      return DeviceLink(
        player: scripted.player,
        load: (film, place, {required replace}) {
          // A device on its way says nothing yet.
          if (widget.does != _Does.starting) _say(PlayerPhase.playing);
          return const ElsewhereLoad.taken();
        },
        stop: (film) => null,
      );
    },
    onMoved: (result, device) => _script(),
  );

  void _say(PlayerPhase phase, {String? inHandsOf}) => _device?.show(
    ElsewhereState(
      phase: phase,
      item: 'film',
      position: const Duration(minutes: 12),
      length: const Duration(minutes: 90),
      can: const {PlayerAction.play, PlayerAction.pause},
      inHandsOf: inHandsOf,
    ),
  );

  /// Once it plays there, the device does what was chosen.
  void _script() {
    switch (widget.does) {
      case _Does.nothing || _Does.starting || _Does.playing:
        break;
      case _Does.paused:
        _say(PlayerPhase.paused);
      case _Does.loading:
        _say(PlayerPhase.waiting);
      case _Does.away:
        _device?.show(const ElsewhereState.away('timed out'));
      case _Does.gone:
        _device?.show(const ElsewhereState.gone('It was switched off.'));
      case _Does.theirs:
        _say(PlayerPhase.playing, inHandsOf: 'Sam');
    }
  }

  @override
  void initState() {
    super.initState();
    if (widget.does != _Does.nothing) {
      unawaited(_elsewhere.playOn(_living, 'film', title: 'The long film'));
    }
  }

  @override
  void dispose() {
    _elsewhere.dispose();
    unawaited(_player.dispose());
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final look = LookTokens.of(context);
    Widget picture(IconData icon) => ColoredBox(
      color: look.raised,
      child: Center(child: Icon(icon, size: 48, color: look.muted)),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 16),
                child: Text(
                  'The long film',
                  style: Theme.of(context).textTheme.titleMedium,
                ),
              ),
            ),
            ElsewhereButton(
              elsewhere: _elsewhere,
              item: 'film',
              title: 'The long film',
            ),
            const SizedBox(width: 8),
          ],
        ),
        Expanded(
          child: ElsewherePlace(
            elsewhere: _elsewhere,
            item: 'film',
            picture: picture(Icons.movie_outlined),
            builder: (context, away) =>
                away ?? picture(Icons.play_circle_outline),
          ),
        ),
        // In an app this is `ShellFrame.dock`, on every page.
        ElsewhereBar(elsewhere: _elsewhere),
      ],
    );
  }
}
//<

//> elsewhere_moved
/// The sentence for each thing a move can come to: `moveMessage(...)?.showIn(notices)` shows it as a notice.
Widget elsewhereMoved(BuildContext context) {
  final results = [
    const MoveResult(MoveOutcome.moved, reasons: {MoveReason.stillThere}),
    const MoveResult(MoveOutcome.moved, reasons: {MoveReason.silenced}),
    const MoveResult(MoveOutcome.moved, reasons: {MoveReason.atNewest}),
    const MoveResult(MoveOutcome.failed, reasons: {MoveReason.noAnswer}),
    const MoveResult(MoveOutcome.failed, reasons: {MoveReason.anotherItem}),
    const MoveResult(
      MoveOutcome.failed,
      reasons: {MoveReason.refused},
      detail: 'it cannot play this',
    ),
    const MoveResult(MoveOutcome.failed, reasons: {MoveReason.error}),
  ];
  return ListView(
    children: [
      for (final result in results)
        if (moveMessage(
              AppWords.of(context),
              result,
              device: 'Living room',
              hear: () {},
            )
            case final message?)
          SettingsRow(title: message.text, description: message.action?.label),
    ],
  );
}
//<
