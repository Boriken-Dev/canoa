import 'package:desktop_drop/desktop_drop.dart';
import 'package:file_selector/file_selector.dart' show XFile;
import 'package:flutter/foundation.dart' show kIsWeb, visibleForTesting;
import 'package:flutter/gestures.dart' show HitTestResult;
import 'package:material_ui/material_ui.dart';

import '../session_store.dart';
import '../shell/view_drops.dart';
import 'composer.dart';

/// [child] as a place a file can be dropped on to attach it to [session]: a desktop's drop hands over paths, and a browser's the
/// files themselves, heard in the document of the window the view is drawn in.
class AttachDrop extends StatelessWidget {
  const AttachDrop({
    super.key,
    required this.store,
    required this.session,
    required this.kit,
    required this.child,
    @visibleForTesting this.browser = kIsWeb,
    @visibleForTesting this.listen = listenFileDrops,
  });

  final SessionStore store;
  final ChatSession session;
  final ComposerKit kit;
  final Widget child;

  /// Whether the drop comes through a browser's document, and what listens there: a test gives both, without a browser.
  final bool browser;
  final FileDropListener listen;

  @override
  Widget build(BuildContext context) {
    if (!store.canAttach(session)) return child;
    if (browser) return _BrowserDrop(store: store, session: session, kit: kit, listen: listen, child: child);
    if (kit.statFile == null) return child;
    return DropTarget(
      onDragDone: (details) async {
        final messenger = ScaffoldMessenger.of(context);
        final problems = await addPaths(store, session, [
          for (final file in details.files)
            if (file.path.isNotEmpty) file.path,
        ], kit);
        if (problems.isNotEmpty) messenger.showSnackBar(SnackBar(content: Text(problems.join('\n'))));
      },
      child: child,
    );
  }
}

class _BrowserDrop extends StatefulWidget {
  const _BrowserDrop({required this.store, required this.session, required this.kit, required this.listen, required this.child});

  final SessionStore store;
  final ChatSession session;
  final ComposerKit kit;
  final FileDropListener listen;
  final Widget child;

  @override
  State<_BrowserDrop> createState() => _BrowserDropState();
}

class _BrowserDropState extends State<_BrowserDrop> {
  int? _viewId;
  VoidCallback? _stop;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final view = View.maybeOf(context)?.viewId;
    if (_stop != null && view == _viewId) return;
    // Moved to another view (another window): the old document is let go and the new one heard.
    _stop?.call();
    _viewId = view;
    _stop = widget.listen(view, accepts: _onTarget, onFiles: _dropped);
  }

  @override
  void dispose() {
    _stop?.call();
    super.dispose();
  }

  bool _onTarget(Offset where) {
    // The target takes the drop when Flutter's own hit test at that point, in that view, reaches it: a tab kept under `Offstage`, a
    // place under a dialog or a menu, and one scrolled out of sight are not on the path.
    final target = context.findRenderObject();
    final view = _viewId;
    if (target == null || !target.attached || view == null) return false;
    final result = HitTestResult();
    WidgetsBinding.instance.hitTestInView(result, where, view);
    return result.path.any((entry) => identical(entry.target, target));
  }

  Future<void> _dropped(List<XFile> files) async {
    final messenger = ScaffoldMessenger.maybeOf(context);
    final attachments = SessionAttachments(widget.store, widget.session, widget.kit);
    final problems = await attachments.addFiles([
      for (final file in files) (name: file.name, path: file.path, mimeType: file.mimeType, read: file.readAsBytes),
    ]);
    if (problems.isNotEmpty) messenger?.showSnackBar(SnackBar(content: Text(problems.join('\n'))));
  }

  // An empty part of the child would miss the path (a column hits only what it draws), so the target counts wherever it is, and lets
  // what is behind it be hit too.
  @override
  Widget build(BuildContext context) => MetaData(behavior: HitTestBehavior.translucent, child: widget.child);
}
