import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:flutter/widgets.dart';

import 'view_drops.dart';

/// [child] in a browser window of its own, where a file dropped outside any place that takes it must not make the browser open the
/// file and leave the app: every drag of files over the window is answered while this is drawn (it shows it cannot be dropped where no
/// place takes it), and the files are given to no one. Where a
/// place takes files it hears the drop itself ([listenFileDrops]); elsewhere this changes nothing.
class DropGuard extends StatefulWidget {
  const DropGuard({super.key, required this.child});

  final Widget child;

  @override
  State<DropGuard> createState() => _DropGuardState();
}

class _DropGuardState extends State<DropGuard> {
  int? _viewId;
  VoidCallback? _stop;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (!kIsWeb) return;
    final view = View.maybeOf(context)?.viewId;
    if (_stop != null && view == _viewId) return;
    _stop?.call();
    _viewId = view;
    _stop = listenFileDrops(view, accepts: (_) => false, onFiles: (_) {});
  }

  @override
  void dispose() {
    _stop?.call();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
