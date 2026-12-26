import 'package:caney/shell.dart' show NoticeKind, ShellNotices;
import 'package:caney/window_files.dart' show openLink;
import 'package:flutter/widgets.dart' show BuildContext;

import 'l10n/app_text.dart';

/// Asks the system to open [address] from the window [context] is drawn in, and says in a notice, with the address, when it was not
/// opened: a refused address (one with a user name before its host), a browser that took none, or a build that cannot open one.
/// Call it from the click that asked. Returns whether it was asked for.
Future<bool> openAddress(BuildContext context, Uri address) async {
  // Taken before anything is awaited: the click may have closed what holds [context] by the time the answer comes.
  final notices = ShellNotices.maybeOf(context);
  final said = notOpenedText(context, address);
  bool opened;
  try {
    opened = await openLink(context, address);
  } on Object {
    opened = false;
  }
  if (!opened) notices?.show(said, kind: NoticeKind.error);
  return opened;
}

/// What is said of an address that was not opened: that it was not, and where it points, for the person to look at and copy.
String notOpenedText(BuildContext context, Uri address) => AppText.of(context)('link.not_opened', {'address': '$address'});
