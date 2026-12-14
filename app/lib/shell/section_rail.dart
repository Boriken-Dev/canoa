import 'package:material_ui/material_ui.dart';

import '../assistant/assistant.dart';
import '../assistant/assistant_button.dart';
import '../l10n/app_text.dart';
import '../store/store_jobs.dart';
import '../store/tasks_area.dart';
import '../theme/look.dart';
import 'account_corner.dart';
import 'sections.dart';

/// The vertical selector at the window's far left: an icon for each section with its name in a tooltip and for a screen reader,
/// and at its foot the sections that sit there and the account. The section index is hidden or shown from the layout controls
/// at the window's top right, never from here.
class SectionRail extends StatelessWidget {
  const SectionRail({
    super.key,
    required this.sections,
    required this.selected,
    required this.onSelect,
    this.account,
    this.accountDetail,
    this.avatar,
    this.onSignOut,
    this.onSwitchUser,
    this.accountItems = const [],
    this.tasks,
    this.assistant,
    this.assistantKeys,
  });

  /// The assistant, whose button sits at the foot while the host has one.
  final AssistantController? assistant;

  /// The keys that open the assistant as the person has them set.
  final String? assistantKeys;

  /// The width of the selector.
  static const width = 56.0;

  final List<AppSection> sections;
  final String selected;
  final ValueChanged<String> onSelect;

  /// Who is signed in (a name or an email address), null where nobody is: the local app. The corner draws their initials.
  final String? account;

  /// Where they are signed in, under their name in the account menu.
  final String? accountDetail;

  /// The person's picture, when one is known; the corner draws it in place of the initials.
  final ImageProvider? avatar;

  /// Ends the sign-in; the menu has Sign out only where this is set.
  final Future<void> Function()? onSignOut;

  /// Goes to where another person signs in; the menu has Switch user only where this is set.
  final VoidCallback? onSwitchUser;

  /// More entries for the account menu, between Switch user and Sign out.
  final List<AccountMenuItem> accountItems;

  /// The host's installs and updates, whose button sits at the foot once there is one to show.
  final StoreJobs? tasks;

  Widget _item(BuildContext context, AppSection section) {
    final scheme = Theme.of(context).colorScheme;
    final on = section.id == selected;
    return Semantics(
      button: true,
      selected: on,
      label: section.label,
      excludeSemantics: true,
      child: Tooltip(
        message: section.tooltip ?? section.label,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
          child: Material(
            color: on ? context.look.selected : Colors.transparent,
            borderRadius: BorderRadius.circular(10),
            child: InkWell(
              key: ValueKey('section ${section.id}'),
              borderRadius: BorderRadius.circular(10),
              onTap: () => onSelect(section.id),
              child: SizedBox(
                height: 44,
                child: section.symbol == null
                    ? Icon(section.icon, size: 22, color: on ? scheme.primary : scheme.onSurfaceVariant)
                    : SymbolIcon(section.symbol!, size: 22, color: on ? scheme.primary : scheme.onSurfaceVariant),
              ),
            ),
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final top = [for (final section in sections) if (!section.atFoot) section];
    final foot = [for (final section in sections) if (section.atFoot) section];
    return Material(
      color: context.look.rail,
      child: SizedBox(
        width: width,
        child: Column(children: [
          const SizedBox(height: 10),
          for (final section in top) _item(context, section),
          const Spacer(),
          if (assistant != null) AssistantButton(controller: assistant!, keys: assistantKeys),
          if (tasks != null) TasksButton(jobs: tasks!),
          for (final section in foot) _item(context, section),
          AccountCorner(
            name: account,
            detail: accountDetail,
            avatar: avatar,
            items: [
              if (onSwitchUser != null)
                AccountMenuItem(id: 'switch', label: context.t('account.switch_user'), symbol: 'switch_user', onSelected: onSwitchUser!),
              ...accountItems,
              if (onSignOut != null)
                AccountMenuItem(id: 'sign-out', label: context.t('shell.sign_out'), symbol: 'sign_out', danger: true, onSelected: () => onSignOut!()),
            ],
          ),
          const SizedBox(height: 8),
        ]),
      ),
    );
  }
}
