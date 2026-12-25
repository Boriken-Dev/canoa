import 'package:caney/shell.dart' show NoticeKind, ShellNotices;
import 'package:caney/window_files.dart' show copyText;
import 'package:flutter/widgets.dart' show BuildContext;

import 'l10n/app_text.dart';

/// Puts [text] on the clipboard from the window [context] is drawn in, and says so in a notice when the platform would not take it,
/// so that nothing is left believing it was copied. With [done] a notice says it is there. Call it from the click or key that asked.
/// Returns whether the text is on the clipboard.
Future<bool> copyWithNotice(BuildContext context, String text, {String? done}) async {
  // Taken before anything is awaited: the click may have closed what holds [context] by the time the answer comes.
  final notices = ShellNotices.maybeOf(context);
  final failed = AppText.of(context)('clipboard.failed');
  final copied = await copyText(context, text);
  if (copied) {
    if (done != null) notices?.show(done, kind: NoticeKind.success);
  } else {
    notices?.show(failed, kind: NoticeKind.error);
  }
  return copied;
}
