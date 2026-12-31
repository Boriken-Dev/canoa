// Asking whether what somebody else has on a device may be replaced. caney's own: no library exports it.
import 'dart:async';

import 'package:caney/appearance.dart';
import 'package:caney/shell.dart';
import 'package:caney/text.dart';
import 'package:material_ui/material_ui.dart';

import 'devices.dart';

/// The pages a `PlayElsewhere` can ask on: where one of its pieces is mounted, the latest last.
final _pages = Expando<Set<BuildContext>>();

/// Notes [context] as a page [elsewhere] can ask on, until it is unmounted or [AskedOn] is.
void askableOn(Object elsewhere, BuildContext context) =>
    (_pages[elsewhere] ??= {}).add(context);

/// Asks on a page of [elsewhere]'s pieces, until [over] completes and takes the question away. True to replace what
/// is on [device], false to leave it, null where there is no page to ask on.
Future<bool?> askToReplace(
  Object elsewhere,
  PlayDevice device,
  Future<void> over,
) {
  final pages = _pages[elsewhere]?..removeWhere((page) => !page.mounted);
  final page = pages
      ?.where((page) => Navigator.maybeOf(page) != null)
      .lastOrNull;
  if (page == null) return Future.value();
  BuildContext? dialog;
  var gone = false;
  void take() {
    final context = dialog;
    if (context == null || !context.mounted) return;
    final route = ModalRoute.of(context);
    if (route != null && route.isActive) {
      Navigator.of(context).removeRoute(route);
    }
  }

  final answer = showShellDialog<bool>(
    page,
    builder: (context) {
      dialog = context;
      // Over before it was ever drawn.
      if (gone) WidgetsBinding.instance.addPostFrameCallback((_) => take());
      return ReplaceDialog(
        device: device,
        onKeep: () => Navigator.of(context).pop(false),
        onReplace: () => Navigator.of(context).pop(true),
      );
    },
  );
  unawaited(
    over.then((_) {
      gone = true;
      take();
    }),
  );
  // Dismissed: it is left as it is.
  return answer.then((yes) => yes ?? false);
}

/// "Somebody is using NAME. Play this instead?"
class ReplaceDialog extends StatelessWidget {
  const ReplaceDialog({
    super.key,
    required this.device,
    required this.onKeep,
    required this.onReplace,
  });

  final PlayDevice device;
  final VoidCallback onKeep, onReplace;

  @override
  Widget build(BuildContext context) {
    final words = AppWords.of(context);
    final name = oneLine(device.name);
    final question = switch (device.shape) {
      PlayDeviceShape.television ||
      PlayDeviceShape.screen => 'elsewhere.replaceWatching',
      PlayDeviceShape.speaker => 'elsewhere.replaceListening',
      PlayDeviceShape.group ||
      PlayDeviceShape.other => 'elsewhere.replaceUsing',
    };
    return ShellDialog(
      title: name,
      body: Text(words(question, {'device': name})),
      actions: [
        TextButton(
          autofocus: true,
          onPressed: onKeep,
          child: Text(words('elsewhere.keep')),
        ),
        HeldBack(
          child: FilledButton(
            onPressed: onReplace,
            child: Text(words('elsewhere.replace')),
          ),
        ),
      ],
    );
  }
}

/// A piece of [elsewhere]'s on a page: while it is there, that page is one to ask on.
class AskedOn extends StatefulWidget {
  const AskedOn({super.key, required this.elsewhere, required this.child});

  final Object elsewhere;
  final Widget child;

  @override
  State<AskedOn> createState() => _AskedOnState();
}

class _AskedOnState extends State<AskedOn> {
  @override
  void initState() {
    super.initState();
    askableOn(widget.elsewhere, context);
  }

  @override
  void didUpdateWidget(AskedOn old) {
    super.didUpdateWidget(old);
    if (identical(old.elsewhere, widget.elsewhere)) return;
    _pages[old.elsewhere]?.remove(context);
    askableOn(widget.elsewhere, context);
  }

  @override
  void dispose() {
    _pages[widget.elsewhere]?.remove(context);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
