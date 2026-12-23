import 'package:caney/shell.dart' show NoticeKind, NoticeView, ShellNotices, ShellNoticesScope;
import 'package:material_ui/material_ui.dart';

/// A queue of the app's notices, each kind as long as a snack bar stood: four seconds, two for a copy or an export said done
/// ([NoticeKind.success]), twenty with an action; an error stays until it is dismissed.
ShellNotices canoaNotices() => ShellNotices(
  durations: const {
    NoticeKind.info: Duration(seconds: 4),
    NoticeKind.success: Duration(seconds: 2),
    NoticeKind.warning: Duration(seconds: 4),
    NoticeKind.error: null,
  },
  actionDuration: const Duration(seconds: 20),
);

/// A window of the app's own (a conversation, a file or a terminal undocked) with notices of its own, drawn along its bottom over
/// every page and dialog in it. Goes in its MaterialApp's builder, around the navigator.
class WindowNotices extends StatefulWidget {
  const WindowNotices({super.key, required this.child});

  final Widget child;

  @override
  State<WindowNotices> createState() => _WindowNoticesState();
}

class _WindowNoticesState extends State<WindowNotices> {
  final _notices = canoaNotices();

  @override
  void dispose() {
    _notices.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ShellNoticesScope(
    notices: _notices,
    // Above the navigator there is no overlay for the notice's tooltips: this one is the notice's own.
    child: Overlay.wrap(
      child: Stack(children: [
        Positioned.fill(child: widget.child),
        Positioned(left: 0, right: 0, bottom: 0, child: NoticeView(notices: _notices)),
      ]),
    ),
  );
}
