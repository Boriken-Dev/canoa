import 'dart:async';

import 'package:caney/shell.dart' show NoticeKind, ShellNotices;
import 'package:caney/window_files.dart' show FileDropArea, WindowFile;
import 'package:desktop_drop/desktop_drop.dart';
import 'package:flutter/foundation.dart' show kIsWeb, visibleForTesting;
import 'package:material_ui/material_ui.dart';

import '../session_store.dart';
import 'composer.dart';

/// [child] as a place a file can be dropped on to attach it to [session]. In a browser it is caney's [FileDropArea], which hears the
/// drop in whichever window the conversation is drawn and gives it only to what the person sees there. On a desktop it is
/// `desktop_drop`'s target, which hears only the app's first window and hands over paths.
class AttachDrop extends StatelessWidget {
  const AttachDrop({
    super.key,
    required this.store,
    required this.session,
    required this.kit,
    required this.child,
    @visibleForTesting this.browser = kIsWeb,
  });

  final SessionStore store;
  final ChatSession session;
  final ComposerKit kit;
  final Widget child;

  /// Whether the drop comes through a browser's document: a test says so without a browser.
  final bool browser;

  @override
  Widget build(BuildContext context) {
    if (!store.canAttach(session)) return child;
    if (browser) return FileDropArea(onFiles: (files) => unawaited(_dropped(context, files)), child: child);
    if (kit.statFile == null) return child;
    return DropTarget(
      onDragDone: (details) async {
        final notices = ShellNotices.maybeOf(context);
        final problems = await addPaths(store, session, [
          for (final file in details.files)
            if (file.path.isNotEmpty) file.path,
        ], kit);
        if (problems.isNotEmpty) notices?.show(problems.join('\n'), kind: NoticeKind.error);
      },
      child: child,
    );
  }

  Future<void> _dropped(BuildContext context, List<WindowFile> files) async {
    final notices = ShellNotices.maybeOf(context);
    final problems = await SessionAttachments(store, session, kit).addFiles([for (final file in files) pickedFile(file)]);
    if (problems.isNotEmpty) notices?.show(problems.join('\n'), kind: NoticeKind.error);
  }
}
