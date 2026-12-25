import 'package:material_ui/material_ui.dart';

import '../l10n/app_text.dart';

// The one way the Store offers to see what a press would do before it does it. Install, Update and Update all do their work at the
// press; beside each is a small arrow whose menu holds "See what changes first", which opens the plan with a button of its own.

/// The width under which the screen is a phone's, where a target is at least [touchTarget] square.
const double phoneWidth = 600;
const double touchTarget = 44;

/// The small arrow at the side of a button: one target of its own, named for a screen reader and for a pointer, whose menu has the
/// one entry that shows the plan first. [name] is the thing the button acts on, as "Update all" or a program's title.
class SeeFirstArrow extends StatefulWidget {
  const SeeFirstArrow({super.key, required this.name, required this.onReview});

  final String name;
  final VoidCallback? onReview;

  @override
  State<SeeFirstArrow> createState() => _SeeFirstArrowState();
}

class _SeeFirstArrowState extends State<SeeFirstArrow> {
  final _menu = GlobalKey<PopupMenuButtonState<int>>();

  @override
  Widget build(BuildContext context) {
    final phone = MediaQuery.sizeOf(context).width < phoneWidth;
    final side = phone ? touchTarget : 32.0;
    final label = context.t('store.options_for', {'name': widget.name});
    final enabled = widget.onReview != null;
    // A node of its own, with its own name, so that a screen reader finds the arrow as a second target and not as a part of the card
    // it is in; the menu inside it is the one a touch or a key opens.
    return Semantics(
      container: true,
      button: true,
      enabled: enabled,
      label: label,
      onTap: enabled ? () => _menu.currentState?.showButtonMenu() : null,
      excludeSemantics: true,
      child: SizedBox.square(
        key: const Key('see-first-arrow'),
        dimension: side,
        child: PopupMenuButton<int>(
          key: _menu,
          tooltip: label,
          enabled: enabled,
          padding: EdgeInsets.zero,
          icon: const Icon(Icons.arrow_drop_down),
          onSelected: (_) => widget.onReview?.call(),
          itemBuilder: (menu) => [
            PopupMenuItem<int>(
              key: const Key('see-first'),
              value: 0,
              height: phone ? touchTarget : kMinInteractiveDimension,
              child: Text(menu.t('store.see_first')),
            ),
          ],
        ),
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
    return Row(mainAxisSize: MainAxisSize.min, children: [Flexible(child: button), SeeFirstArrow(name: name, onReview: onPressed == null ? null : onReview)]);
  }
}
