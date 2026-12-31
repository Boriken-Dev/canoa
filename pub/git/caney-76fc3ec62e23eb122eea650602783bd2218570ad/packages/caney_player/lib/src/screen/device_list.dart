import 'dart:async';

import 'package:caney/appearance.dart';
import 'package:caney/shell.dart';
import 'package:caney/text.dart';
import 'package:material_ui/material_ui.dart';

import 'choices.dart';
import 'devices.dart';
import 'play_elsewhere.dart';
import 'said.dart';

/// The list's height stays as devices come and go, so that no row moves under a press.
const _height = 320.0;

/// Shows the devices [item] can play on, the one in use first. `ElsewhereButton` opens it; call it from a press for
/// an entry of a menu of the app's own.
Future<void> showPlayDevices<T extends Object>(
  BuildContext context,
  PlayElsewhere<T> elsewhere, {
  required T item,
  String? title,
  Duration? start,
}) {
  elsewhere.listShown?.call(true);
  return showShellDialog<void>(
    context,
    maxWidth: 480,
    builder: (context) => _DeviceList<T>(
      elsewhere: elsewhere,
      item: item,
      title: title,
      start: start,
    ),
  );
}

class _DeviceList<T extends Object> extends StatefulWidget {
  const _DeviceList({
    required this.elsewhere,
    required this.item,
    required this.title,
    required this.start,
  });

  final PlayElsewhere<T> elsewhere;
  final T item;
  final String? title;
  final Duration? start;

  @override
  State<_DeviceList<T>> createState() => _DeviceListState<T>();
}

class _DeviceListState<T extends Object> extends State<_DeviceList<T>> {
  /// Every device seen since the list opened, each where it first came.
  final _seen = <String, PlayDevice>{};

  /// The one last at the top: it stays there, so that no row moves up.
  PlayDevice? _top;

  /// A row has said what a press on it would stop: its line stays.
  bool _noted = false;

  @override
  void dispose() {
    final told = widget.elsewhere.listShown;
    // Not as the tree is taken down: what the app changes then may draw.
    if (told != null) scheduleMicrotask(() => told(false));
    super.dispose();
  }

  void _take(PlayDevice device, {required bool ask}) {
    final elsewhere = widget.elsewhere;
    final navigator = Navigator.of(context);
    void take() => unawaited(
      elsewhere.playOn(
        device,
        widget.item,
        title: widget.title,
        start: widget.start,
      ),
    );
    if (!ask) {
      navigator.pop();
      take();
      return;
    }
    final words = AppWords.of(context);
    final name = oneLine(device.name);
    final question = switch (device.shape) {
      PlayDeviceShape.television ||
      PlayDeviceShape.screen => 'elsewhere.replaceWatching',
      PlayDeviceShape.speaker => 'elsewhere.replaceListening',
      PlayDeviceShape.group ||
      PlayDeviceShape.other => 'elsewhere.replaceUsing',
    };
    unawaited(
      showShellDialog<void>(
        context,
        builder: (context) => ShellDialog(
          title: name,
          body: Text(words(question, {'device': name})),
          actions: [
            TextButton(
              autofocus: true,
              onPressed: () => Navigator.of(context).pop(),
              child: Text(words('elsewhere.keep')),
            ),
            HeldBack(
              child: FilledButton(
                onPressed: () {
                  navigator
                    ..pop()
                    ..pop();
                  take();
                },
                child: Text(words('elsewhere.replace')),
              ),
            ),
          ],
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final words = AppWords.of(context);
    return ShellDialog(
      title: words('elsewhere.listTitle'),
      scrolls: false,
      body: SizedBox(
        height: _height,
        child: SingleChildScrollView(
          child: ListenableBuilder(
            listenable: widget.elsewhere,
            builder: (context, _) => Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: _rows(context),
            ),
          ),
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: Text(words('elsewhere.close')),
        ),
      ],
    );
  }

  List<Widget> _rows(BuildContext context) {
    final words = AppWords.of(context);
    final look = LookTokens.of(context);
    final elsewhere = widget.elsewhere;
    final search = elsewhere.search.value;
    for (final device in search.devices) {
      _seen[device.id] = device;
    }
    final found = {for (final device in search.devices) device.id};
    final on = elsewhere.current;
    // The one at the top: where it is going, else where it is, else where it was.
    final held = elsewhere.movingTo ?? on?.device;
    final first = _top = held ?? _top;
    final others = [
      for (final device in _seen.values)
        if (device.id != first?.id) device,
    ];
    final why = search.why;
    final muted = TextStyle(color: look.muted);
    Widget line(Widget child) => Padding(
      padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 12),
      child: child,
    );
    // What a press on another device would end, said before the press.
    final ends = on != null && on.item != widget.item && stoppable(on)
        ? words(
            on.title == null
                ? 'elsewhere.replacesUntitled'
                : 'elsewhere.replaces',
            {
              'title': oneLine(on.title ?? ''),
              'device': oneLine(on.device.name),
            },
          )
        : null;
    _noted = _noted || ends != null;
    String about(PlayDevice device) => [
      if (device.model case final model?) oneLine(model),
      words('elsewhere.shape.${device.shape.name}'),
    ].join(' · ');
    return [
      if (first != null) ...[
        SettingsRow(
          leading: Icon(shapeIcon(first.shape), color: look.accent),
          title: oneLine(first.name),
          description: elsewhere.moving
              ? movingSays(words, elsewhere, slow: false)
              : held == null
              ? about(first)
              : deviceSays(words, on!),
          // Nothing is on it any more: it is one to choose again.
          onTap: elsewhere.moving || held != null
              ? null
              : () {
                  if (found.contains(first.id)) {
                    _take(first, ask: first.inUse);
                  }
                },
        ),
        if (!elsewhere.moving && held == null)
          // The room the buttons had.
          line(
            const Visibility(
              visible: false,
              maintainSize: true,
              maintainAnimation: true,
              maintainState: true,
              child: FilledButton(onPressed: null, child: Text('')),
            ),
          )
        else if (elsewhere.moving)
          line(
            Align(
              alignment: AlignmentDirectional.centerStart,
              child: FilledButton(
                // The list goes with it: a second press would else land on a device.
                onPressed: elsewhere.canCancel
                    ? () {
                        Navigator.of(context).pop();
                        elsewhere.cancel();
                      }
                    : null,
                child: Text(words('elsewhere.keep')),
              ),
            ),
          )
        else
          line(
            HereOrThere<T>(
              elsewhere: elsewhere,
              page: widget.item,
              before: () => Navigator.of(context).pop(),
              more: [
                if (on!.item != widget.item || !stoppable(on))
                  OutlinedButton(
                    onPressed: () => _take(on.device, ask: on.inOtherHands),
                    child: Text(words('elsewhere.playThis')),
                  ),
              ],
            ),
          ),
        // The slow notice has its room from the start: it moves no row as it comes or goes.
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 16),
          child: Visibility(
            visible: elsewhere.takingLong,
            maintainSize: true,
            maintainAnimation: true,
            maintainState: true,
            child: Semantics(
              liveRegion: true,
              child: Text(
                words('elsewhere.slow', {'device': oneLine(first.name)}),
                style: muted,
              ),
            ),
          ),
        ),
        if (others.isNotEmpty) Divider(height: 1, color: look.border),
      ],
      for (final device in others)
        Opacity(
          key: ValueKey(device.id),
          opacity: found.contains(device.id) ? 1 : .5,
          child: SettingsRow(
            leading: Icon(shapeIcon(device.shape)),
            title: oneLine(device.name),
            description: [
              about(device),
              ?ends ?? (_noted ? '\u00a0' : null),
            ].join('\n'),
            // As wide whatever it says, so that the line beside it does not wrap anew and move the rows below.
            value: IndexedStack(
              alignment: AlignmentDirectional.centerEnd,
              index: !found.contains(device.id)
                  ? 2
                  : device.inUse
                  ? 1
                  : 0,
              children: [
                const SizedBox.shrink(),
                Text(words('elsewhere.inUse')),
                Text(words('elsewhere.notFound')),
              ],
            ),
            // One that is gone keeps its row and the focus of a remote.
            onTap: () {
              if (found.contains(device.id)) {
                _take(device, ask: device.inUse);
              }
            },
          ),
        ),
      // After the rows: what it says moves none of them.
      if (why != null)
        line(
          Semantics(
            liveRegion: true,
            child: Text(
              why.words != null
                  ? oneLine(why.words!, most: 400)
                  : words('elsewhere.${why.key}'),
              style: muted,
            ),
          ),
        )
      else if (search.looking)
        line(
          Row(
            children: [
              const ExcludeSemantics(child: _Looking()),
              const SizedBox(width: 12),
              Expanded(child: Text(words('elsewhere.looking'), style: muted)),
            ],
          ),
        )
      else if (others.isEmpty && first == null)
        line(Text(words('elsewhere.none'), style: muted)),
    ];
  }
}

class _Looking extends StatelessWidget {
  const _Looking();

  @override
  Widget build(BuildContext context) => SizedBox.square(
    dimension: 16,
    child: CircularProgressIndicator(
      strokeWidth: 2,
      value: MediaQuery.disableAnimationsOf(context) ? .75 : null,
    ),
  );
}
