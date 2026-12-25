import 'dart:async';

import 'package:caney/shell.dart' show ShellDialog, ShellDismissal, showShellDialog;
import 'package:material_ui/material_ui.dart';

import '../l10n/app_text.dart';

/// What a dialog that holds a form tells the one that shows it: whether something is written in it that a dismissal would throw
/// away, and whether it is at work and must not be closed from outside.
class DialogGuard {
  /// Something the person wrote or changed is in the form.
  bool Function() dirty = () => false;

  /// The form is at work (a sign-in, a save): it is closed by its own result, not by a press outside it or a key.
  bool Function() busy = () => false;
}

/// Shows the form [builder] draws as a dialog in the middle of the window, or a sheet at the bottom of a narrow one. A press outside
/// it, Escape, back and a sheet pulled down first ask whether to throw away what is written in it ([DialogGuard.dirty]), and do
/// nothing while it is at work ([DialogGuard.busy]); the dialog's own buttons close it as they do.
Future<T?> showFormDialog<T>(
  BuildContext context, {
  required Widget Function(BuildContext context, DialogGuard guard) builder,
  String? label,
  double maxWidth = 560,
}) {
  final guard = DialogGuard();
  final words = AppText.of(context);
  BuildContext? inside;
  var asking = false;

  Future<void> discard() async {
    final over = inside;
    if (asking || over == null || !over.mounted) return;
    asking = true;
    final throwAway = await showShellDialog<bool>(
      over,
      label: words('dialog.discard_title'),
      builder: (ask) => ShellDialog(
        title: words('dialog.discard_title'),
        body: Text(words('dialog.discard_body')),
        actions: [
          TextButton(onPressed: () => Navigator.pop(ask, false), child: Text(words('dialog.discard_keep'))),
          FilledButton(key: const Key('dialog-discard'), onPressed: () => Navigator.pop(ask, true), child: Text(words('dialog.discard'))),
        ],
      ),
    );
    asking = false;
    if (throwAway == true && over.mounted) Navigator.pop(over);
  }

  return showShellDialog<T>(
    context,
    label: label,
    maxWidth: maxWidth,
    builder: (dialog) {
      inside = dialog;
      return builder(dialog, guard);
    },
    dismissible: (ShellDismissal cause) {
      if (guard.busy()) return false;
      if (!guard.dirty()) return true;
      unawaited(discard());
      return false;
    },
  );
}
