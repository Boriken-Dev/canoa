import 'dart:async';

import 'package:caney/shell.dart' show ShellDialog;
import 'package:flutter/services.dart' show FilteringTextInputFormatter;
import 'package:material_ui/material_ui.dart';

import '../desktop/control_client.dart' show hostWords;
import '../forms/form_dialog.dart';
import '../l10n/app_text.dart';
import 'account_models.dart';
import 'accounts_controller.dart';

/// Where the login of [account] is kept and who may use it together: the vault and its item, how many at once, copies for the
/// sessions, and who has it now, each of whom may be made to let go. What is written holds from the account's next session. A refusal
/// is shown in the host's own words.
class AccountKeepingDialog extends StatefulWidget {
  const AccountKeepingDialog({super.key, required this.accounts, required this.account, required this.vaults, this.copies = false, this.guard});

  final AccountsController accounts;
  final AccountInfo account;

  /// The vaults of the host that can keep a login.
  final List<String> vaults;

  /// Whether a renewal replaces logins of the account's kind, so that sessions may run on copies.
  final bool copies;

  /// Told whether something was written or chosen, and whether it is being saved.
  final DialogGuard? guard;

  @override
  State<AccountKeepingDialog> createState() => _AccountKeepingDialogState();
}

class _AccountKeepingDialogState extends State<AccountKeepingDialog> {
  late final _item = TextEditingController(text: widget.account.item ?? '');
  late final _uses = TextEditingController(text: widget.account.usesAtOnce?.toString() ?? '');
  late String _vault = widget.account.vault ?? '';
  late bool _copies = widget.account.sessionCopies;
  late List<AccountHolder> _holders = widget.account.holders;
  bool _saving = false;
  String? _problem;
  late final String _opened;

  String _signature() => [_vault, _item.text, _uses.text, '$_copies'].join('\u0001');

  @override
  void initState() {
    super.initState();
    _opened = _signature();
    widget.guard
      ?..dirty = (() => _signature() != _opened)
      ..busy = (() => _saving);
  }

  @override
  void dispose() {
    _item.dispose();
    _uses.dispose();
    super.dispose();
  }

  Future<void> _run(Future<void> Function() work) async {
    setState(() {
      _saving = true;
      _problem = null;
    });
    try {
      await work();
    } on Object catch (error) {
      if (mounted) setState(() => _problem = hostWords(error));
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  Future<void> _save() => _run(() async {
    final item = _item.text.trim();
    await widget.accounts.keep(
      widget.account.name,
      vault: _vault.isEmpty ? null : _vault,
      item: item.isEmpty ? null : item,
      usesAtOnce: int.tryParse(_uses.text),
      sessionCopies: _copies,
    );
    if (mounted) Navigator.pop(context);
  });

  Future<void> _free(AccountHolder holder) => _run(() async {
    await widget.accounts.free(widget.account.name, holder.id);
    if (mounted) setState(() => _holders = [for (final each in _holders) if (each.id != holder.id) each]);
  });

  @override
  Widget build(BuildContext context) {
    final text = AppText.of(context);
    final scheme = Theme.of(context).colorScheme;
    final muted = Theme.of(context).textTheme.bodySmall?.copyWith(color: scheme.onSurfaceVariant);
    return ShellDialog(
      key: const Key('account-keep-dialog'),
      title: text('accounts.keep.title', {'name': widget.account.name}),
      body: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        DropdownButtonFormField<String>(
          key: const Key('account-keep-vault'),
          isExpanded: true,
          initialValue: _vault,
          decoration: InputDecoration(labelText: text('accounts.keep.vault')),
          items: [
            DropdownMenuItem(value: '', child: Text(text('accounts.keep.vault_default'))),
            for (final each in {...widget.vaults, if (_vault.isNotEmpty) _vault}) DropdownMenuItem(value: each, child: Text(each)),
          ],
          onChanged: _saving ? null : (picked) => setState(() => _vault = picked ?? ''),
        ),
        const SizedBox(height: 4),
        Text(text('accounts.keep.vault_help'), style: muted),
        const SizedBox(height: 12),
        TextField(
          key: const Key('account-keep-item'),
          controller: _item,
          enabled: !_saving,
          decoration: InputDecoration(labelText: text('accounts.keep.item'), helperText: text('accounts.keep.item_help'), helperMaxLines: 3),
        ),
        const SizedBox(height: 12),
        TextField(
          key: const Key('account-keep-uses'),
          controller: _uses,
          enabled: !_saving,
          keyboardType: TextInputType.number,
          inputFormatters: [FilteringTextInputFormatter.digitsOnly],
          decoration: InputDecoration(labelText: text('accounts.keep.uses'), helperText: text('accounts.keep.uses_help'), helperMaxLines: 3),
        ),
        if (widget.copies || _copies)
          SwitchListTile(
            key: const Key('account-keep-copies'),
            contentPadding: EdgeInsets.zero,
            title: Text(text('accounts.keep.copies')),
            subtitle: Text(text('accounts.keep.copies_help')),
            value: _copies,
            onChanged: _saving ? null : (on) => setState(() => _copies = on),
          ),
        if (_holders.isNotEmpty) ...[
          const SizedBox(height: 12),
          Text(text('accounts.keep.holders'), style: Theme.of(context).textTheme.titleSmall),
          for (final holder in _holders)
            Row(key: Key('account-holder ${holder.id}'), children: [
              Expanded(child: Text(text(holder.renews ? 'accounts.keep.renews' : 'accounts.keep.uses_it', {'name': holder.name}))),
              TextButton(
                key: Key('account-free ${holder.id}'),
                onPressed: _saving ? null : () => unawaited(_free(holder)),
                child: Text(text('accounts.keep.free')),
              ),
            ]),
          Text(text('accounts.keep.free_help'), style: muted),
        ],
        if (_problem case final problem?)
          Padding(padding: const EdgeInsets.only(top: 10), child: Text(problem, key: const Key('account-keep-problem'), style: TextStyle(color: scheme.error))),
      ]),
      actions: [
        TextButton(key: const Key('account-keep-cancel'), onPressed: _saving ? null : () => Navigator.pop(context), child: Text(text('common.cancel'))),
        FilledButton(key: const Key('account-keep-save'), onPressed: _saving ? null : () => unawaited(_save()), child: Text(text('common.save'))),
      ],
    );
  }
}
