import 'dart:async';

import 'package:caney/shell.dart' show confirmRemoval;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' show CopyButton, SecretRequestCard;
import 'package:material_ui/material_ui.dart';

import '../brand.dart';
import '../chat/session_views.dart' show secretWords;
import '../l10n/app_text.dart';
import '../settings/off_switch.dart';
import '../settings/setting_layers.dart';
import 'provider_setup.dart';
import 'secrets_controller.dart';
import 'secrets_host.dart';
import 'unlock_dialog.dart';

/// What the row says of how long it is kept.
String secretKeptText(SecretRow row) {
  final left = row.expiresIn;
  return switch (row.kept) {
    'stored' => 'Stored',
    'session' => 'This conversation',
    _ when left != null => '${_span(left)} left',
    _ => 'Until ${Brand.name} closes',
  };
}

String _span(int seconds) {
  if (seconds >= 3600) return '${(seconds / 3600).ceil()} h';
  if (seconds >= 60) return '${(seconds / 60).ceil()} min';
  return '$seconds s';
}

/// The Secrets section's page: the vault the index chose (or all of them), with what the host holds for the agents (where each is kept, what it is called, how long it has left), with the value
/// hidden until the person asks to see it, forget, and a way to set one by hand. A list never holds a value.
class SecretsPage extends StatefulWidget {
  const SecretsPage({super.key, required this.controller, this.refreshEvery = const Duration(seconds: 30)});

  final SecretsController controller;

  /// How often the table is read again so the time left stays true; null reads it only when asked.
  final Duration? refreshEvery;

  @override
  State<SecretsPage> createState() => _SecretsPageState();
}

class _SecretsPageState extends State<SecretsPage> {
  Timer? _timer;

  SecretsController get _secrets => widget.controller;

  @override
  void initState() {
    super.initState();
    _secrets.addListener(_changed);
    WidgetsBinding.instance.addPostFrameCallback((_) => unawaited(_secrets.refresh()));
    final every = widget.refreshEvery;
    if (every != null) _timer = Timer.periodic(every, (_) => unawaited(_secrets.refresh()));
  }

  @override
  void dispose() {
    _timer?.cancel();
    _secrets.removeListener(_changed);
    super.dispose();
  }

  void _changed() {
    if (mounted) setState(() {});
  }

  Future<void> _forget(SecretRow row) async {
    if (await confirmRemoval(
      context,
      title: 'Forget ${row.name}?',
      body: row.foreign
          ? '${row.name} is a credential another program keeps in the ${row.provider} vault. Forgetting it deletes it there, and that program will ask for it again. ${Brand.name} cannot bring it back.'
          : row.kept == 'stored'
          ? '${row.name} is taken out of the ${row.provider} vault. An agent that asks for it again will ask you.'
          : '${Brand.name} stops holding ${row.name}. An agent that asks for it again will ask you.',
      action: 'Forget it',
    )) {
      await _secrets.forget(row);
    }
  }

  Future<void> _share(SecretRow row, String id) async {
    await showDialog<void>(context: context, builder: (_) => ShareSecretDialog(controller: _secrets, id: id));
  }

  Future<void> _editProvider(SecretEntry entry) async {
    await showSecretProviderSetup(context, _secrets, editing: entry);
    if (mounted) unawaited(_secrets.refresh());
  }

  Future<void> _removeProvider(SecretEntry entry) async {
    if (await confirmRemoval(
      context,
      title: 'Remove ${entry.name}?',
      body: '${Brand.name} stops using this setup. What it kept for you in its own store stays there.',
      action: 'Remove it',
    )) {
      await _secrets.removeEntry(entry.name);
    }
  }

  /// What the chosen vault is: what it can do, its settings and, for one the person set up, a way to change or take it away.
  Widget _vault(SecretEntry entry, ThemeData theme, ColorScheme scheme) {
    final info = _secrets.infoOf(entry);
    final can = [if (entry.canStore) 'keeps what you give it', if (entry.canList) 'lists what it holds', if (entry.needsPerson) 'asks you for a value'];
    final settings = <String>[
      for (final each in entry.settings.entries) '${each.key}: ${each.value}',
      for (final each in entry.from.entries) '${each.key}: the secret ${each.value.name} of ${each.value.entry}',
    ];
    return Padding(
      key: Key('secrets-vault ${entry.name}'),
      padding: const EdgeInsets.only(bottom: 12),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Text('${entry.title}${can.isEmpty ? '' : ': ${can.join(', ')}'}', style: theme.textTheme.bodyMedium),
        if (info?.description case final description?) Text(description, style: theme.textTheme.bodySmall?.copyWith(color: scheme.onSurfaceVariant)),
        if (entry.layer case final layer?) LayerWords(layer: SettingLayer(context.t('secrets.layer', {'layer': layer}))),
        // Reset takes the person's own entry out, so the other layer's shows again.
        if (entry.overrides case final layer?)
          LayerWords(layer: SettingLayer(context.t('secrets.layer.overrides', {'layer': layer}), onReset: () => unawaited(_secrets.removeEntry(entry.name)))),
        if (entry.layer != null || entry.off)
          Row(mainAxisSize: MainAxisSize.min, children: [
            OffSwitch(
              key: Key('secret-vault-switch ${entry.name}'),
              on: !entry.off,
              label: context.t('switch.turn', {'name': entry.name}),
              onChanged: (on) => unawaited(_secrets.switchEntry(entry.name, on: on)),
            ),
            if (entry.off) ...[const SizedBox(width: 8), const OffBadge()],
          ]),
        if (entry.lock case final lock?) _lock(entry, lock, theme, scheme),
        const SizedBox(height: 8),
        for (final line in settings) Text(line, key: Key('secrets-vault-setting ${entry.name} $line'), style: theme.textTheme.bodySmall),
        if (entry.knownAs case final id?)
          Row(children: [
            Flexible(child: SelectableText(context.t('secrets.known_as', {'id': id}), key: Key('secrets-known-as ${entry.name}'), style: theme.textTheme.bodySmall)),
            CopyButton(text: id, tooltip: context.t('secrets.known_as.copy')),
          ]),
        if (entry.setUp)
          Wrap(spacing: 8, children: [
            if (!entry.off && (info?.hasSettings ?? true))
              OutlinedButton.icon(key: Key('secret-provider ${entry.name}'), onPressed: () => unawaited(_editProvider(entry)), icon: const Icon(Icons.tune, size: 18), label: const Text('Change its settings')),
            if (entry.layer == null && entry.overrides == null)
              TextButton.icon(key: Key('secret-vault-remove ${entry.name}'), onPressed: () => unawaited(_removeProvider(entry)), icon: Icon(Icons.delete_outline, size: 18, color: scheme.error), label: const Text('Remove this vault')),
          ])
        else
          Text('Built in: nothing to set up.', style: theme.textTheme.bodySmall?.copyWith(color: scheme.onSurfaceVariant)),
      ]),
    );
  }

  Future<void> _unlock(SecretEntry entry) async {
    await showDialog<void>(context: context, builder: (_) => UnlockDialog(controller: _secrets, entry: entry));
    if (mounted) unawaited(_secrets.refresh());
  }

  /// Whether the vault can be read now, and for one that is locked a way to unlock it.
  Widget _lock(SecretEntry entry, SecretLock lock, ThemeData theme, ColorScheme scheme) {
    final word = lock.unavailable ? 'unavailable' : (lock.makesStore ? 'not_made' : (lock.locked ? 'locked' : 'unlocked'));
    final unlockWith = lock.unlockWith?.split(':');
    return Padding(
      key: Key('secrets-lock ${entry.name}'),
      padding: const EdgeInsets.only(top: 8),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Row(children: [
          Icon(lock.locked ? Icons.lock_outline : (lock.unavailable ? Icons.block : Icons.lock_open_outlined), size: 18, color: lock.locked ? scheme.error : scheme.onSurfaceVariant),
          const SizedBox(width: 8),
          Text(context.t('secrets.lock.$word'), key: Key('secrets-lock-state ${entry.name} $word'), style: theme.textTheme.bodyMedium),
        ]),
        if (lock.locked) Text(context.t(lock.makesStore ? 'secrets.lock.make_note' : 'secrets.lock.locked_note'), style: theme.textTheme.bodySmall?.copyWith(color: scheme.onSurfaceVariant)),
        if (!lock.makesStore && lock.why != null) Text(lock.why!, key: Key('secrets-lock-why ${entry.name}'), style: theme.textTheme.bodySmall?.copyWith(color: scheme.onSurfaceVariant)),
        if (unlockWith != null && unlockWith.length > 1)
          Text(context.t('secrets.lock.unlock_with', {'entry': unlockWith.first, 'name': unlockWith.skip(1).join(':')}), style: theme.textTheme.bodySmall),
        if (lock.locked)
          Padding(
            padding: const EdgeInsets.only(top: 8),
            child: FilledButton.tonalIcon(
              key: Key('secret-unlock ${entry.name}'),
              onPressed: () => unawaited(_unlock(entry)),
              icon: const Icon(Icons.lock_open, size: 18),
              label: Text(context.t(lock.makesStore ? 'secrets.lock.make' : 'secrets.lock.unlock')),
            ),
          ),
      ]),
    );
  }

  Future<void> _set() async {
    final chosen = _secrets.chosen;
    await showDialog<void>(context: context, builder: (_) => SetSecretDialog(controller: _secrets, initialEntry: chosen != null && chosen.acceptsValues ? chosen.name : null));
    if (mounted) unawaited(_secrets.refresh());
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final chosen = _secrets.chosen;
    final rows = _secrets.visible;
    return Padding(
      key: const Key('secrets-page'),
      padding: const EdgeInsets.all(16),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Row(children: [
          Expanded(child: Text(chosen?.name ?? 'All vaults', key: const Key('secrets-title'), style: theme.textTheme.titleLarge)),
          IconButton(key: const Key('secrets-refresh'), tooltip: 'Read the list again', icon: const Icon(Icons.refresh), onPressed: () => unawaited(_secrets.refresh())),
          if (chosen == null || chosen.acceptsValues) FilledButton.icon(key: const Key('secret-set'), onPressed: _set, icon: const Icon(Icons.add), label: const Text('Set a secret')),
        ]),
        const SizedBox(height: 4),
        Text(
          'What the host holds for your agents. An agent gets a handle to a secret, never the value, and using one still asks you as any command does.',
          style: theme.textTheme.bodySmall?.copyWith(color: scheme.onSurfaceVariant),
        ),
        const SizedBox(height: 12),
        if (chosen != null) _vault(chosen, theme, scheme),
        if (_secrets.problem case final problem?) Padding(padding: const EdgeInsets.only(bottom: 8), child: SelectableText(problem, key: const Key('secrets-problem'), style: TextStyle(color: scheme.error))),
        for (final MapEntry(key: name, value: why) in _secrets.visibleUnread.entries)
          Padding(
            padding: const EdgeInsets.only(bottom: 8),
            child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
              Icon(Icons.info_outline, size: 18, color: scheme.onSurfaceVariant),
              const SizedBox(width: 8),
              Expanded(
                child: SelectableText(context.t('secrets.unread', {'name': name, 'why': why}), key: Key('secrets-unread $name'), style: theme.textTheme.bodySmall),
              ),
            ]),
          ),
        if (_secrets.loading && rows.isEmpty) const LinearProgressIndicator(),
        if (!_secrets.loading && rows.isEmpty && _secrets.problem == null && _secrets.visibleUnread.isEmpty)
          Text(
            chosen == null ? 'Nothing is kept. A secret an agent asks you for and you choose to keep appears here.' : 'Nothing is kept in this vault.',
            key: const Key('secrets-empty'),
          ),
        if (rows.isNotEmpty)
          Expanded(
            child: SingleChildScrollView(
              child: SingleChildScrollView(
                scrollDirection: Axis.horizontal,
                child: DataTable(
                  key: const Key('secrets-table'),
                  columnSpacing: 20,
                  columns: [
                    if (chosen == null) const DataColumn(label: Text('Vault')),
                    const DataColumn(label: Text('Name')),
                    const DataColumn(label: Text('Value')),
                    const DataColumn(label: Text('Kept')),
                    const DataColumn(label: Text('')),
                  ],
                  rows: [for (final row in rows) _row(row, scheme, showVault: chosen == null)],
                ),
              ),
            ),
          ),
      ]),
    );
  }

  DataRow _row(SecretRow row, ColorScheme scheme, {required bool showVault}) {
    final value = _secrets.shown(row);
    return DataRow(key: ValueKey('secret ${row.key}'), cells: [
      if (showVault) DataCell(Text(row.provider)),
      DataCell(Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
        Text(row.name, key: Key('secret-name ${row.key}')),
        if (row.foreign)
          Text(
            row.summary == null ? 'Another program\'s' : 'Another program\'s, for ${row.summary}',
            key: Key('secret-foreign ${row.key}'),
            style: Theme.of(context).textTheme.bodySmall?.copyWith(color: scheme.onSurfaceVariant),
          ),
        if (row.copy)
          Text(
            context.t('secrets.copy'),
            key: Key('secret-copy ${row.key}'),
            style: Theme.of(context).textTheme.bodySmall?.copyWith(color: scheme.onSurfaceVariant),
          ),
        if (_secrets.shareableId(row) case final id? when (_secrets.shares[id] ?? const <String>[]).isNotEmpty)
          Text(
            context.t('secrets.share.shown', {'scopes': _secrets.shares[id]!.join(', ')}),
            key: Key('secret-shared ${row.key}'),
            style: Theme.of(context).textTheme.bodySmall?.copyWith(color: scheme.onSurfaceVariant),
          ),
      ])),
      DataCell(Row(mainAxisSize: MainAxisSize.min, children: [
        ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 280),
          child: value == null
              ? const Text('••••••••', key: Key('secret-hidden'))
              : SelectableText(value, key: Key('secret-value ${row.key}'), maxLines: 1, style: const TextStyle(fontFamily: 'monospace')),
        ),
        IconButton(
          key: Key('secret-show ${row.key}'),
          tooltip: value == null ? 'Show the value' : 'Hide the value',
          icon: Icon(value == null ? Icons.visibility_outlined : Icons.visibility_off_outlined, size: 18),
          onPressed: () => unawaited(_secrets.toggle(row)),
        ),
      ])),
      DataCell(Text(secretKeptText(row), key: Key('secret-kept ${row.key}'))),
      DataCell(Row(mainAxisSize: MainAxisSize.min, children: [
        if (_secrets.shareableId(row) case final id?)
          IconButton(
            key: Key('secret-share ${row.key}'),
            tooltip: context.t('secrets.share.action'),
            icon: const Icon(Icons.share_outlined, size: 18),
            onPressed: () => unawaited(_share(row, id)),
          ),
        if (row.canForget)
          IconButton(
            key: Key('secret-forget ${row.key}'),
            tooltip: 'Forget it',
            icon: Icon(Icons.delete_outline, size: 18, color: scheme.error),
            onPressed: () => unawaited(_forget(row)),
          ),
      ])),
    ]);
  }
}

/// Chooses the scopes besides its owners whose extensions may ask the host for the value of the secret [id]. The value is never shown here.
class ShareSecretDialog extends StatefulWidget {
  const ShareSecretDialog({super.key, required this.controller, required this.id});

  final SecretsController controller;
  final String id;

  @override
  State<ShareSecretDialog> createState() => _ShareSecretDialogState();
}

class _ShareSecretDialogState extends State<ShareSecretDialog> {
  late final TextEditingController _scopes = TextEditingController(text: (widget.controller.shares[widget.id] ?? const <String>[]).join(', '));
  String? _problem;
  bool _saving = false;

  @override
  void dispose() {
    _scopes.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    setState(() {
      _saving = true;
      _problem = null;
    });
    final scopes = [for (final scope in _scopes.text.split(RegExp(r'[,\s]+'))) if (scope.isNotEmpty) scope];
    final problem = await widget.controller.share(widget.id, scopes);
    if (!mounted) return;
    if (problem == null) {
      Navigator.pop(context);
    } else {
      setState(() {
        _saving = false;
        _problem = problem;
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return AlertDialog(
      key: const Key('secret-share-dialog'),
      title: Text(context.t('secrets.share.title', {'id': widget.id})),
      content: SizedBox(
        width: 420,
        child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
          TextField(
            key: const Key('secret-share-with'),
            controller: _scopes,
            decoration: InputDecoration(labelText: context.t('secrets.share.with'), helperText: context.t('secrets.share.help'), helperMaxLines: 4),
          ),
          if (_problem != null) Padding(padding: const EdgeInsets.only(top: 8), child: Text(_problem!, key: const Key('secret-share-problem'), style: TextStyle(color: scheme.error))),
        ]),
      ),
      actions: [
        TextButton(key: const Key('secret-share-cancel'), onPressed: _saving ? null : () => Navigator.pop(context), child: Text(context.t('secrets.lock.cancel'))),
        FilledButton(key: const Key('secret-share-save'), onPressed: _saving ? null : _save, child: Text(context.t('secrets.share.save'))),
      ],
    );
  }
}

/// Sets a secret by hand: which vault and what name, then the host's own form, sealed, for the value.
class SetSecretDialog extends StatefulWidget {
  const SetSecretDialog({super.key, required this.controller, this.initialEntry, this.initialName});

  final SecretsController controller;

  /// The entry and the name to start from, for a secret another setup is waiting for.
  final String? initialEntry, initialName;

  @override
  State<SetSecretDialog> createState() => _SetSecretDialogState();
}

class _SetSecretDialogState extends State<SetSecretDialog> {
  late final _name = TextEditingController(text: widget.initialName ?? '');
  late String? _entry = widget.initialEntry;
  SecretSet? _run;

  List<SecretEntry> get _entries => widget.controller.settable;

  @override
  void dispose() {
    _name.dispose();
    final run = _run;
    if (run != null && run.running) run.cancel();
    super.dispose();
  }

  void _start() {
    final entry = _entry ?? (_entries.isEmpty ? null : _entries.first.name);
    final name = _name.text.trim();
    if (entry == null || name.isEmpty) return;
    if (widget.controller.rows.any((row) => row.foreign && row.provider == entry && row.name == name)) {
      unawaited(_confirmShadow(entry, name));
      return;
    }
    _begin(entry, name);
  }

  /// A name another program's credential has: Canoa keeps its own secret by that name and never writes over theirs.
  Future<void> _confirmShadow(String entry, String name) async {
    final sure = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        key: const Key('secret-set-shadow-confirm'),
        title: Text('$name is another program\'s'),
        content: const Text('${Brand.name} will keep its own secret by this name beside that credential and answer to it, and will not change the other program\'s.'),
        actions: [
          TextButton(onPressed: () => Navigator.pop(context, false), child: const Text('Cancel')),
          FilledButton(key: const Key('secret-set-shadow-yes'), onPressed: () => Navigator.pop(context, true), child: const Text('Set it')),
        ],
      ),
    );
    if ((sure ?? false) && mounted) _begin(entry, name);
  }

  void _begin(String entry, String name) {
    final run = widget.controller.set(provider: entry, name: name);
    run.addListener(() {
      if (mounted) setState(() {});
    });
    setState(() => _run = run);
  }

  @override
  Widget build(BuildContext context) {
    final run = _run;
    return AlertDialog(
      key: const Key('secret-set-dialog'),
      title: const Text('Set a secret'),
      content: SizedBox(
        width: 420,
        child: run == null ? _choose() : _asking(run),
      ),
      actions: [
        if (run == null || run.running)
          TextButton(
            key: const Key('secret-set-cancel'),
            onPressed: () {
              run?.cancel();
              Navigator.pop(context);
            },
            child: const Text('Cancel'),
          ),
        if (run == null) FilledButton(key: const Key('secret-set-continue'), onPressed: _start, child: const Text('Continue')),
        if (run != null && !run.running) FilledButton(key: const Key('secret-set-close'), onPressed: () => Navigator.pop(context), child: const Text('Close')),
      ],
    );
  }

  Widget _choose() {
    final entries = _entries;
    final chosen = _entry ?? (entries.isEmpty ? null : entries.first.name);
    return Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      DropdownButtonFormField<String>(
        key: const Key('secret-set-provider'),
        initialValue: chosen,
        decoration: const InputDecoration(labelText: 'Vault'),
        items: [for (final entry in entries) DropdownMenuItem(value: entry.name, child: Text('${entry.name} (${entry.title})'))],
        onChanged: (value) => setState(() => _entry = value),
      ),
      const SizedBox(height: 8),
      TextField(key: const Key('secret-set-name'), controller: _name, decoration: const InputDecoration(labelText: 'Name', helperText: 'What an agent asks for it by')),
      const SizedBox(height: 8),
      Text(
        'The value is typed in the next step, in a form only this app and the host can read.',
        style: Theme.of(context).textTheme.bodySmall,
      ),
    ]);
  }

  Widget _asking(SecretSet run) {
    final asking = run.asking;
    final scheme = Theme.of(context).colorScheme;
    return SingleChildScrollView(
      child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        if (asking != null)
          SecretRequestCard(
            key: ValueKey('secret-set-ask ${asking.request.context.requestId}'),
            request: asking.request,
            environment: asking.environment,
            agent: Brand.name,
            words: secretWords(AppText.of(context)),
            onReply: run.answer,
          ),
        if (run.running && asking == null) const Wrap(crossAxisAlignment: WrapCrossAlignment.center, children: [SizedBox(width: 16, height: 16, child: CircularProgressIndicator(strokeWidth: 2)), SizedBox(width: 12), Text('Waiting for the host')]),
        if (run.done) const SelectableText('It is set.', key: Key('secret-set-done')),
        if (run.cancelled) const SelectableText('Nothing was set.', key: Key('secret-set-cancelled')),
        if (run.problem case final problem?) SelectableText('It was not set: $problem', key: const Key('secret-set-failed'), style: TextStyle(color: scheme.error)),
      ]),
    );
  }
}
