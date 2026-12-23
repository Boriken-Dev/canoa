import 'package:material_ui/material_ui.dart';

import '../chat/palette.dart' show assistantKeys;
import '../l10n/app_text.dart';
import '../theme/look.dart';
import 'assistant.dart';

/// The rail's button for the assistant: there only while the host has one, lit while its panel is up.
class AssistantButton extends StatelessWidget {
  const AssistantButton({super.key, required this.controller, this.keys});

  final AssistantController controller;

  /// The keys that open it as the person has them set, for the tooltip; the default ones when null.
  final String? keys;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: controller,
    builder: (context, _) {
      if (!controller.configured) return const SizedBox.shrink();
      final scheme = Theme.of(context).colorScheme;
      final on = controller.shown;
      final label = context.t('assistant.open', {'keys': keys ?? assistantKeys});
      return Semantics(
        button: true,
        selected: on,
        label: label,
        excludeSemantics: true,
        child: Tooltip(
          message: label,
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
            child: Material(
              color: on ? context.shellLook.selected : Colors.transparent,
              borderRadius: BorderRadius.circular(10),
              child: InkWell(
                key: const Key('assistant-button'),
                borderRadius: BorderRadius.circular(10),
                onTap: controller.toggle,
                child: SizedBox(
                  height: 44,
                  child: Icon(Icons.auto_awesome_outlined, size: 22, color: on ? scheme.primary : scheme.onSurfaceVariant),
                ),
              ),
            ),
          ),
        ),
      );
    },
  );
}
