import 'dart:async';

import 'package:caney/shell.dart' show NoticeKind, ShellNotices;
import 'package:caney/window_files.dart' show FileDropArea, WindowFile;
import 'package:flutter/foundation.dart' show kIsWeb, visibleForTesting;
import 'package:material_ui/material_ui.dart';

import '../session_store.dart';
import 'composer.dart';

/// [child] as a place a file can be dropped on to attach it to [session]: caney's [FileDropArea], which hears the drop in whichever
/// window the conversation is drawn, the first one or a window of its own, and gives it only to what the person sees there. A
/// desktop's files come with their paths and are added by them, with the checks a path has; where paths cannot be read
/// ([ComposerKit.statFile] null) a desktop takes no drop. A browser's are read when sent.
class AttachDrop extends StatelessWidget {
  const AttachDrop({
    super.key,
    required this.store,
    required this.session,
    required this.kit,
    required this.child,
    @visibleForTesting this.desktop = !kIsWeb,
  });

  final SessionStore store;
  final ChatSession session;
  final ComposerKit kit;
  final Widget child;

  /// Whether the files come from a desktop, with their paths: a test says so for a browser.
  final bool desktop;

  @override
  Widget build(BuildContext context) {
    if (!store.canAttach(session) || (desktop && kit.statFile == null)) return child;
    return FileDropArea(onFiles: (files) => unawaited(_dropped(context, files)), child: child);
  }

  Future<void> _dropped(BuildContext context, List<WindowFile> files) async {
    final notices = ShellNotices.maybeOf(context);
    final problems = await SessionAttachments(store, session, kit).addGiven(files, desktop: desktop);
    if (problems.isNotEmpty) notices?.show(problems.join('\n'), kind: NoticeKind.error);
  }
}
