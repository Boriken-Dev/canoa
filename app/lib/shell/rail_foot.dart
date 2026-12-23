import 'package:material_ui/material_ui.dart';

import '../assistant/assistant.dart';
import '../assistant/assistant_button.dart';
import '../l10n/app_text.dart';
import '../store/store_jobs.dart';
import '../store/tasks_area.dart';
import 'account_corner.dart';

/// What sits at the foot of the section rail, under the sections that sit there: the assistant's button while the host has one,
/// the host's tasks once there is one, and the account.
class RailFoot extends StatelessWidget {
  const RailFoot({
    super.key,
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

  /// The assistant, whose button shows while the host has one.
  final AssistantController? assistant;

  /// The keys that open the assistant as the person has them set.
  final String? assistantKeys;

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

  /// The host's installs and updates, whose button shows once there is one to show.
  final StoreJobs? tasks;

  @override
  Widget build(BuildContext context) => Column(mainAxisSize: MainAxisSize.min, children: [
    if (assistant != null) AssistantButton(controller: assistant!, keys: assistantKeys),
    if (tasks != null) TasksButton(jobs: tasks!),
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
  ]);
}
