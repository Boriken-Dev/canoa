import 'package:desktop_drop/desktop_drop.dart';
import 'package:file_selector/file_selector.dart' show XFile;
import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:material_ui/material_ui.dart';

import '../session_store.dart';
import '../shell/view_drops.dart';
import 'composer.dart';

/// [child] as a place a file can be dropped on to attach it to [session]: a desktop's drop hands over paths, and a browser's the
/// files themselves, heard in the document of the window the view is drawn in.
class AttachDrop extends StatelessWidget {
  const AttachDrop({super.key, required this.store, required this.session, required this.kit, required this.child});

  final SessionStore store;
  final ChatSession session;
  final ComposerKit kit;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    if (!store.canAttach(session)) return child;
    if (kIsWeb) return _BrowserDrop(store: store, session: session, kit: kit, child: child);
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
  const _BrowserDrop({required this.store, required this.session, required this.kit, required this.child});

  final SessionStore store;
  final ChatSession session;
  final ComposerKit kit;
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
    _stop = listenFileDrops(view, accepts: _onTarget, onFiles: _dropped);
  }

  @override
  void dispose() {
    _stop?.call();
    super.dispose();
  }

  bool _onTarget(Offset where) {
    final box = context.findRenderObject();
    if (box is! RenderBox || !box.attached) return false;
    return (box.localToGlobal(Offset.zero) & box.size).contains(where);
  }

  Future<void> _dropped(List<XFile> files) async {
    final messenger = ScaffoldMessenger.maybeOf(context);
    final attachments = SessionAttachments(widget.store, widget.session, widget.kit);
    final problems = await attachments.addFiles([
      for (final file in files) (name: file.name, path: file.path, mimeType: file.mimeType, read: file.readAsBytes),
    ]);
    if (problems.isNotEmpty) messenger?.showSnackBar(SnackBar(content: Text(problems.join('\n'))));
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
