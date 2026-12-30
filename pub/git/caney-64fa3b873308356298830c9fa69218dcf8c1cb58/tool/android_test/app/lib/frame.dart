// A `PictureFrame` as over live television: controls that go by themselves, a list that takes a first Back for itself and
// a list that does its own walk. Each change is logged, so that a press of a remote can be counted.
import 'dart:async';

import 'package:caney/caney.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

final _layers = PictureLayers();

void framePage(BuildContext context) => unawaited(
  Navigator.of(context, rootNavigator: true)
      .push(
        MaterialPageRoute<void>(
          builder: (_) => const Scaffold(body: _FramePage()),
        ),
      )
      .then((_) => debugPrint('lab frame: page left')),
);

/// Opens [list] in the frame: `channels` or `walks`.
void frameList(String list) => _layers.open(list);

class _FramePage extends StatefulWidget {
  const _FramePage();

  @override
  State<_FramePage> createState() => _FramePageState();
}

class _FramePageState extends State<_FramePage> {
  /// Whether the list of channels is in a group, which Back leaves before it closes the list.
  var _inGroup = true;

  @override
  void initState() {
    super.initState();
    _layers.addListener(_tell);
  }

  @override
  void dispose() {
    _layers.removeListener(_tell);
    super.dispose();
  }

  void _tell() => debugPrint(
    'lab frame: list ${_layers.openList}, controls ${_layers.controlsShown}',
  );

  bool _back() {
    if (!_inGroup) return false;
    _inGroup = false;
    debugPrint('lab frame: group left');
    return true;
  }

  static Widget _button(String name) => ToolButton(
    icon: Icons.circle,
    tooltip: name,
    autofocus: name == 'Play',
    onPressed: () => debugPrint('lab frame: pressed $name'),
  );

  @override
  Widget build(BuildContext context) => PictureFrame(
    layers: _layers,
    picture: const ColoredBox(color: Color(0xff204060)),
    hideWhileFocused: true,
    bottom: Row(
      children: [
        for (final name in ['Play', 'Stop']) _button(name),
      ],
    ),
    lists: {
      'channels': PictureList(
        edge: PictureEdge.start,
        onBack: _back,
        builder: (_) => Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            for (var i = 1; i <= 3; i++)
              ListTile(
                autofocus: i == 1,
                title: Text('Channel $i'),
                onTap: () => debugPrint('lab frame: channel $i'),
              ),
          ],
        ),
      ),
      'walks': PictureList(
        edge: PictureEdge.end,
        walk: false,
        builder: (_) => Focus(
          autofocus: true,
          onKeyEvent: (_, event) {
            if (event is! KeyDownEvent ||
                !{
                  LogicalKeyboardKey.arrowDown,
                  LogicalKeyboardKey.select,
                }.contains(event.logicalKey)) {
              return KeyEventResult.ignored;
            }
            debugPrint('lab frame: list hears ${event.logicalKey.keyLabel}');
            return KeyEventResult.handled;
          },
          child: const SizedBox(width: 300, child: Text('Walks by itself')),
        ),
      ),
    },
  );
}
