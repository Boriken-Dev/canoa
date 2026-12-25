import 'package:material_ui/material_ui.dart';

import '../l10n/app_text.dart';

// The one way the Store offers to see what a press would do before it does it. Install, Update and Update all do their work at the
// press; beside each is a small arrow whose menu holds "See what changes first", which opens the plan with a button of its own.

/// The width under which the screen is a phone's, where a target is at least [touchTarget] square.
const double phoneWidth = 600;
const double touchTarget = 44;

/// The small arrow at the side of a button: one target of its own, named for a screen reader and for a pointer, whose menu has the
/// one entry that shows the plan first. [name] is the thing the button acts on, as "Update all" or a program's title.
class SeeFirstArrow extends StatelessWidget {
  const SeeFirstArrow({super.key, required this.name, required this.onReview});

  final String name;
  final VoidCallback? onReview;

  @override
  Widget build(BuildContext context) {
    final phone = MediaQuery.sizeOf(context).width < phoneWidth;
    final side = phone ? touchTarget : 32.0;
    final label = context.t('store.options_for', {'name': name});
    return SizedBox.square(
      dimension: side,
      child: PopupMenuButton<int>(
        key: const Key('see-first-arrow'),
        tooltip: label,
        enabled: onReview != null,
        padding: EdgeInsets.zero,
        icon: const Icon(Icons.arrow_drop_down),
        onSelected: (_) => onReview?.call(),
        itemBuilder: (menu) => [
          PopupMenuItem<int>(
            key: const Key('see-first'),
            value: 0,
            height: phone ? touchTarget : kMinInteractiveDimension,
            child: Text(menu.t('store.see_first')),
          ),
        ],
      ),
    );
  }
}

/// A filled button with the arrow of [SeeFirstArrow] at its side: pressing the button does the work, the arrow's menu shows the plan.
class SplitButton extends StatelessWidget {
  const SplitButton({super.key, required this.name, required this.label, required this.onPressed, required this.onReview, this.icon, this.tonal = false, this.buttonKey});

  /// What the button acts on, for the arrow's name.
  final String name;
  final Widget label;
  final VoidCallback? onPressed;

  /// Shows the plan first; null leaves the arrow out.
  final VoidCallback? onReview;
  final Widget? icon;
  final bool tonal;

  /// The key of the button itself, apart from the key of the control.
  final Key? buttonKey;

  @override
  Widget build(BuildContext context) {
    final button = switch ((tonal, icon)) {
      (true, final icon?) => FilledButton.tonalIcon(key: buttonKey, onPressed: onPressed, icon: icon, label: label),
      (true, null) => FilledButton.tonal(key: buttonKey, onPressed: onPressed, child: label),
      (false, final icon?) => FilledButton.icon(key: buttonKey, onPressed: onPressed, icon: icon, label: label),
      (false, null) => FilledButton(key: buttonKey, onPressed: onPressed, child: label),
    };
    if (onReview == null) return button;
    return Row(mainAxisSize: MainAxisSize.min, children: [button, SeeFirstArrow(name: name, onReview: onPressed == null ? null : onReview)]);
  }
}
