import 'dart:async';

import 'package:caney/shell.dart' show NoticeKind, ShellNotices, confirmRemoval;
import 'package:coqui_acp_chat/accounts.dart' show LoginMethodInfo;
import 'package:coqui_acp_chat/coqui_acp_chat.dart' show UsageReport;
import 'package:material_ui/material_ui.dart';

import '../brand.dart';
import '../forms/form_dialog.dart';
import '../desktop/control_client.dart' show hostWords;
import '../roles/roles_section.dart';
import '../l10n/app_text.dart';
import '../providers/provider_catalog.dart';
import '../settings/network_routes.dart';
import '../settings/settings_row.dart';
import '../sources/source_icons.dart';
import '../store/programs.dart';
import 'account_keeping.dart';
import 'account_models.dart';
import 'account_screens.dart';
import 'accounts_controller.dart';
import 'pools_section.dart';
import 'usage_view.dart';

/// Settings › Accounts: a group per account provider (an agent's own sign-ins, or a maker such as LiteLLM) listing its accounts (name, kind, endpoint, whether it is signed in or a session holds
/// it, and what the sessions on it last heard of its allowances), with Add account, sign in again, which entries offer it, and
/// Remove. Management is the host's of this computer: a client on the network only picks among what an entry offers.
class AccountsSection extends StatefulWidget {
  const AccountsSection({super.key, required this.controller, this.routes, this.programs});

  final AccountsController controller;
  final ProgramStores? programs;

  /// The host's network routes, which an account may be given one of for its own requests; null where there is no host to ask.
  final NetworkRoutes? routes;

  @override
  State<AccountsSection> createState() => _AccountsSectionState();
}

class _AccountsSectionState extends State<AccountsSection> {
  final _usageOpen = <String>{};

  AccountsController get _accounts => widget.controller;

  @override
  void initState() {
    super.initState();
    _accounts.addListener(_changed);
    // Asking notifies, which a build in progress cannot take: ask once this frame is done.
    WidgetsBinding.instance.addPostFrameCallback(
      (_) => unawaited(_accounts.refresh()),
    );
  }

  @override
  void dispose() {
    _accounts.removeListener(_changed);
    super.dispose();
  }

  void _changed() {
    if (mounted) setState(() {});
  }

  Future<void> _add(String provider) async {
    await showCanoaAccountDialog(context, _accounts, provider: provider, programs: widget.programs);
    if (mounted) unawaited(_accounts.refresh());
  }

  Future<void> _again(AccountInfo account, LoginMethodInfo? method) =>
      showCanoaAccountDialog(context, _accounts, signIn: _accounts.begin(provider: account.provider, name: account.name, method: method?.id, again: true));

  /// Offers [account] to [entry], or stops. An entry no `peers` restricts is open to every paired key (the extension, a phone,
  /// the web app): the person is told so before an account that may be billed per use is offered there.
  Future<void> _offer(AccountInfo account, String entry) async {
    final offering = !_accounts.offering(account.name).contains(entry);
    if (offering && _accounts.isOpen(entry)) {
      final sure = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          key: const Key('offer-open-entry'),
          title: Text('Offer ${account.name} in $entry?'),
          content: Text(
            '$entry has no list of keys, so every key paired with this host can start a session on it, running the agent as the user '
            'who runs this host, and sessions there run on '
            '${_accounts.offeredBy(entry).isEmpty ? account.name : 'any account it offers, ${account.name} included'}'
            '${_accounts.offeredBy(entry).isEmpty ? ', which then replaces the login $entry runs on now' : ''}. '
            'Add the keys that may use it to its peers in ${Brand.configFile}, or keep ${account.name} to an entry only this computer reaches.',
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const Text('Do not offer it'),
            ),
            FilledButton(
              key: const Key('offer-open-entry-confirm'),
              onPressed: () => Navigator.pop(context, true),
              child: const Text('Offer it to every paired key'),
            ),
          ],
        ),
      );
      if (sure != true) return;
    }
    await _accounts.setOffered(account, entry, offered: offering);
  }

  Future<void> _route(AccountInfo account) async {
    final routes = widget.routes;
    if (routes == null) return;
    if (!routes.loaded) await routes.refresh();
    if (!mounted) return;
    final picked = await showDialog<String>(
      context: context,
      builder: (_) => AccountRouteDialog(account: account.name, current: account.route, routes: routes),
    );
    if (picked == null || !mounted) return;
    try {
      await routes.setAccountRoute(account.name, picked.isEmpty ? null : picked);
      await _accounts.refresh();
    } on Object catch (error) {
      if (!mounted) return;
      ShellNotices.maybeOf(context)?.show(hostWords(error), kind: NoticeKind.error);
    }
  }

  Future<void> _keep(AccountInfo account) async {
    try {
      final vaults = await _accounts.host.vaults();
      if (!mounted) return;
      final kind = _accounts.catalogIfKnown(account.provider)?.kind(account.kind);
      await showFormDialog<void>(
        context,
        builder: (_, guard) =>
            AccountKeepingDialog(accounts: _accounts, account: account, vaults: vaults, copies: kind?.rotates ?? false, guard: guard),
      );
    } on Object catch (error) {
      if (!mounted) return;
      ShellNotices.maybeOf(context)?.show(hostWords(error), kind: NoticeKind.error);
    }
  }

  Future<void> _remove(AccountInfo account) async {
    final offered = _accounts.offering(account.name);
    if (!await confirmRemoval(
      context,
      title: 'Remove ${account.name}?',
      action: context.t('common.remove'),
      body:
          '${Brand.name} forgets the login it stored for ${account.name} on this computer'
          '${offered.isEmpty ? '' : ' and stops offering it in ${offered.join(', ')}'}. '
          'It does not sign out at ${_accounts.providerNamed(account.provider)?.label ?? account.provider}: a login there stays until you end it.',
    )) {
      return;
    }
    try {
      await _accounts.remove(account);
    } on Object catch (error) {
      if (!mounted) return;
      ShellNotices.maybeOf(context)?.show('Could not remove ${account.name}: $error', kind: NoticeKind.error);
    }
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final muted = Theme.of(
      context,
    ).textTheme.bodySmall?.copyWith(color: scheme.onSurfaceVariant);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(4, 0, 4, 16),
          child: Text(
            'Several logins of one provider can be signed in at once. A source offers the accounts you choose, and each session '
            'runs on one of them. Credentials stay in this computer\'s credential store, never in ${Brand.configFile}.',
            style: muted,
          ),
        ),
        if (_accounts.problem case final problem?)
          Padding(
            padding: const EdgeInsets.only(bottom: 12),
            child: Text(
              problem,
              key: const Key('accounts-problem'),
              style: TextStyle(color: scheme.error),
            ),
          ),
        for (final provider in _accounts.accountProviders)
          SettingsGroup(
            key: Key('accounts-${provider.id}'),
            title: provider.label,
            leading: SourceMark.provider(provider.groupId, size: 20),
            trailing: TextButton.icon(
              key: Key('add-account-${provider.id}'),
              onPressed: () => unawaited(_add(provider.id)),
              icon: const Icon(Icons.add, size: 18),
              label: const Text('Add account'),
            ),
            children: [
              if (_accounts.of(provider.id).isEmpty &&
                  _loginsOf(provider.id).isEmpty)
                SettingsRow(
                  title: 'No account',
                  description: provider.agent != null
                      ? '${provider.label} runs on the login it has where it runs, as before.'
                      : provider.info.description,
                ),
              // The login an agent has where it runs is an account too: the Usage page lists it, so this page does.
              for (final account in _loginsOf(provider.id)) _row(account),
              for (final account in _accounts.of(provider.id)) _row(account),
            ],
          ),
        PoolsGroup(controller: _accounts),
        if (_accounts.roles case final roles?) RolesGroup(roles: roles, accounts: _accounts),
      ],
    );
  }

  /// The automatic `local` accounts of [provider]: nothing is offered, signed in again or removed for them.
  List<AccountInfo> _loginsOf(String provider) => [
    for (final each in _accounts.logins)
      if (each.provider == provider) each,
  ];

  /// The opened usage of [account]: what its sessions heard of its allowances, and for a key what it spent.
  Widget _usage(AccountInfo account, String tag, UsageReport? report) {
    final spent = _accounts.spentOf(account);
    final problem = _accounts.spentProblemOf(account);
    final small = Theme.of(context).textTheme.bodySmall;
    // A key nothing was heard of says what became of its own read, not that usage waits for a session.
    if (spent == null && (report == null || report.buckets.isEmpty)) {
      if (_accounts.readingSpent(account)) {
        return Text(context.t('usage.spent_reading'), key: Key('account-spent-reading $tag'), style: small);
      }
      if (problem != null) return _spentFailed(tag, problem);
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (problem != null) _spentFailed(tag, problem),
        AccountUsageView(key: Key('account-usage-view $tag'), report: report, spent: spent),
      ],
    );
  }

  Widget _spentFailed(String tag, String why) => Text(
    context.t('usage.spent_failed', {'why': why}),
    key: Key('account-spent-failed $tag'),
    style: Theme.of(context).textTheme.bodySmall?.copyWith(color: Theme.of(context).colorScheme.error),
  );

  Widget _row(AccountInfo account) {
    // Every agent's automatic account is named `local`, so the host's id tells them apart.
    final tag = account.automatic ? account.id : account.name;
    final catalog = _accounts.catalogIfKnown(account.provider);
    final kind = catalog?.kind(account.kind);
    final held = account.automatic ? null : _accounts.heldBy(account.name);
    final scheme = Theme.of(context).colorScheme;
    final detail = [
      kind?.title ?? account.kind,
      ?kind?.modelEndpoint,
      account.statusLabel,
      if (held != null) 'held by "$held"',
      if (account.route != null) AppText.of(context)('network.account_route_note', {'name': account.route!}),
    ].join(' · ');
    final entries = _accounts.entriesFor(account);
    final logins = [
      if (catalog != null)
        for (final login in catalog.logins)
          if (login.produces == account.kind) login,
    ];
    final report = _accounts.usageOf(account);
    final open = _usageOpen.contains(tag);
    return Column(
      key: Key('account $tag'),
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        SettingsRow(
          title: account.name,
          leading: SourceMark.provider(
            accountMarkId(account.groupId, account.kind),
            size: 24,
            key: Key('account-mark $tag'),
          ),
          description: detail,
          // The standards it supports say which agents can run on it; the usage opens under them.
          below:
              account.types.isEmpty &&
                  account.fits.isEmpty &&
                  account.unfit.isEmpty &&
                  !open &&
                  account.warnings.isEmpty
              ? null
              : Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    for (var i = 0; i < account.warnings.length; i++)
                      Row(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Icon(
                            Icons.warning_amber_rounded,
                            size: 16,
                            color: scheme.error,
                          ),
                          const SizedBox(width: 4),
                          Expanded(
                            child: Text(
                              account.warnings[i],
                              key: Key('account-warning $tag $i'),
                              style: Theme.of(context).textTheme.bodySmall
                                  ?.copyWith(color: scheme.error),
                            ),
                          ),
                        ],
                      ),
                    if (account.types.isNotEmpty)
                      Text(
                        'Supports ${standardsText(account.types)}',
                        key: Key('account-supports $tag'),
                        style: Theme.of(context).textTheme.bodySmall?.copyWith(
                          color: scheme.onSurfaceVariant,
                        ),
                      ),
                    if (account.fits.isNotEmpty)
                      Text(
                        'Agents: ${account.fits.map(providerCatalog.titleOf).join(', ')}',
                        key: Key('account-agents $tag'),
                        style: Theme.of(context).textTheme.bodySmall?.copyWith(
                          color: scheme.onSurfaceVariant,
                        ),
                      ),
                    for (var i = 0; i < account.unfit.length; i++)
                      Text(
                        switch (account.unfit[i].agent) {
                          final agent? => 'Not for ${providerCatalog.titleOf(agent)}: ${account.unfit[i].why}',
                          null => 'No agent can use it: ${account.unfit[i].why}',
                        },
                        key: Key('account-unfit $tag $i'),
                        style: Theme.of(context).textTheme.bodySmall?.copyWith(
                          color: scheme.onSurfaceVariant,
                        ),
                      ),
                    if (open)
                      Padding(
                        padding: const EdgeInsets.only(top: 4),
                        child: _usage(account, tag, report),
                      ),
                  ],
                ),
          control: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              if (account.status == AccountStatus.needsSignIn)
                Padding(
                  padding: const EdgeInsets.only(right: 8),
                  child: FilledButton.tonal(
                    key: Key('account-sign-in ${account.name}'),
                    onPressed: held != null
                        ? null
                        : () => unawaited(_again(account, logins.firstOrNull)),
                    child: const Text('Sign in'),
                  ),
                ),
              IconButton(
                key: Key('account-usage-toggle $tag'),
                tooltip: open ? 'Hide usage' : 'Show usage',
                icon: Icon(open ? Icons.expand_less : Icons.speed, size: 20),
                onPressed: () {
                  setState(() => open ? _usageOpen.remove(tag) : _usageOpen.add(tag));
                  if (!open) unawaited(_accounts.readSpent(account));
                },
              ),
              if (!account.automatic)
                PopupMenuButton<String>(
                  key: Key('account-menu ${account.name}'),
                  tooltip: 'More',
                  onSelected: (value) {
                    if (value == 'remove') unawaited(_remove(account));
                    if (value == 'route') unawaited(_route(account));
                    if (value == 'keep') unawaited(_keep(account));
                    if (value.startsWith('login:')) {
                      unawaited(
                        _again(
                          account,
                          logins
                              .where((each) => 'login:${each.id}' == value)
                              .firstOrNull,
                        ),
                      );
                    }
                    if (value.startsWith('offer:')) {
                      unawaited(_offer(account, value.substring(6)));
                    }
                  },
                  itemBuilder: (context) => [
                    for (final login in logins)
                      PopupMenuItem(
                        key: Key('account-login ${account.name} ${login.id}'),
                        value: 'login:${login.id}',
                        enabled: held == null,
                        child: Text(
                          logins.length == 1
                              ? 'Sign in again'
                              : 'Sign in again with ${login.title}',
                        ),
                      ),
                    if (entries.isNotEmpty) ...[
                      if (logins.isNotEmpty) const PopupMenuDivider(),
                      const PopupMenuItem(
                        enabled: false,
                        height: 28,
                        child: Text('Offered by'),
                      ),
                      for (final entry in entries)
                        CheckedPopupMenuItem(
                          key: Key('account-offer ${account.name} $entry'),
                          value: 'offer:$entry',
                          checked: _accounts
                              .offering(account.name)
                              .contains(entry),
                          child: Text(entry),
                        ),
                      const PopupMenuDivider(),
                    ],
                    if (widget.routes != null)
                      PopupMenuItem(
                        key: Key('account-route ${account.name}'),
                        value: 'route',
                        child: Text(AppText.of(context)('network.account_route_menu')),
                      ),
                    PopupMenuItem(
                      key: Key('account-keep ${account.name}'),
                      value: 'keep',
                      child: Text(AppText.of(context)('accounts.keep.menu')),
                    ),
                    PopupMenuItem(
                      key: Key('account-remove ${account.name}'),
                      value: 'remove',
                      enabled: held == null,
                      child: Text(
                        held == null ? 'Remove' : 'Remove (a session holds it)',
                        style: TextStyle(
                          color: held == null ? scheme.error : null,
                        ),
                      ),
                    ),
                  ],
                ),
            ],
          ),
        ),
      ],
    );
  }
}
