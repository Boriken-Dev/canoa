import 'dart:async';

import 'package:caney/shell.dart' show NoticeKind, ShellDialog, ShellNotices;
import 'package:flutter/services.dart' show FilteringTextInputFormatter;
import 'package:material_ui/material_ui.dart';

import '../accounts/accounts_controller.dart';
import '../desktop/control_client.dart' show hostWords;
import '../forms/form_dialog.dart';
import '../l10n/app_text.dart';
import '../settings/settings_row.dart';
import '../shell/confirm_remove.dart';
import 'role_served_line.dart' show clockTime;
import 'role_models.dart';
import 'roles_controller.dart';

/// The strategies the host knows, in the order the dialog offers them.
const _strategies = ['priority', 'headroom', 'round_robin', 'least_recent'];

/// The limits of a role's runs, in the order the dialog shows them.
const _limitKeys = ['max_asks', 'ask_minutes', 'attach_bytes', 'max_depth'];

const _kb = 1024, _mb = 1024 * 1024;

/// The unit an attachment's size is shown in: the largest of MB and KB it is whole in, else bytes, so nothing is rounded.
String _unitOf(int bytes) => bytes % _mb == 0 ? 'mb' : bytes % _kb == 0 ? 'kb' : 'b';

int _unitSize(String unit) => switch (unit) {
  'mb' => _mb,
  'kb' => _kb,
  _ => 1,
};

/// The names a role may have: 1 to 32 lower-case letters, digits, hyphens and underscores.
final _roleName = RegExp(r'^[a-z0-9_-]{1,32}$');

/// Settings › Accounts › Roles: a role is a pool named by the work (planner, executor, reviewer, or any the person defines) whose
/// members are agents with an account, a model and an effort, taken in order. Each card says which member serves now, and why each of
/// the others cannot. Roles are written through the host's configuration store.
class RolesGroup extends StatefulWidget {
  const RolesGroup({super.key, required this.roles, required this.accounts});

  final RolesController roles;
  final AccountsController accounts;

  @override
  State<RolesGroup> createState() => _RolesGroupState();
}

class _RolesGroupState extends State<RolesGroup> {
  RolesController get _roles => widget.roles;

  @override
  void initState() {
    super.initState();
    if (!_roles.asked) unawaited(_roles.refresh());
  }

  Future<void> _edit([RoleInfo? role]) async {
    await showFormDialog<void>(context, builder: (_, guard) => RoleDialog(roles: _roles, accounts: widget.accounts, role: role, guard: guard));
  }

  Future<void> _remove(RoleInfo role) async {
    final text = AppText.of(context);
    if (!await confirmRemoval(
      context,
      title: text('roles.remove_title', {'role': role.label}),
      body: text('roles.remove_body'),
      confirmLabel: text('roles.remove'),
      cancelLabel: text('roles.keep'),
      dialogKey: const Key('remove-role'),
      cancelKey: null,
      confirmKey: const Key('remove-role-confirm'),
    )) {
      return;
    }
    try {
      await _roles.remove(role.name);
    } on Object catch (error) {
      if (!mounted) return;
      ShellNotices.maybeOf(context)?.show(hostWords(error), kind: NoticeKind.error);
    }
  }

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: _roles,
      builder: (context, _) {
        final text = AppText.of(context);
        // A host that cannot list roles (no grant for accounts, an older host) has none to show before the person makes one.
        if (_roles.problem != null && _roles.roles.isEmpty) {
          return SettingsGroup(
            key: const Key('roles'),
            title: text('roles.title'),
            leading: const Icon(Icons.alt_route, size: 20),
            children: [
              SettingsRow(title: text('roles.unavailable'), description: _roles.problem),
            ],
          );
        }
        return SettingsGroup(
          key: const Key('roles'),
          title: text('roles.title'),
          leading: const Icon(Icons.alt_route, size: 20),
          trailing: TextButton.icon(
            key: const Key('add-role'),
            onPressed: () => unawaited(_edit()),
            icon: const Icon(Icons.add, size: 18),
            label: Text(text('roles.add')),
          ),
          children: [
            SettingsRow(title: text('roles.intro_title'), description: text('roles.intro')),
            if (_roles.roles.isEmpty) SettingsRow(key: const Key('roles-none'), title: text('roles.none_title'), description: text('roles.none')),
            for (final role in _roles.roles) _row(context, role),
          ],
        );
      },
    );
  }

  Widget _row(BuildContext context, RoleInfo role) {
    final scheme = Theme.of(context).colorScheme;
    final text = AppText.of(context);
    final detail = [
      [for (final each in role.strategy) text('roles.strategy.$each')].join(text('roles.strategy_join')),
      if (role.needs.isNotEmpty) text('roles.needs_line', {'needs': role.needs.join(', ')}),
      if (role.handover == 'ask') text('roles.handover_ask_line'),
    ].join(' · ');
    return SettingsRow(
      key: Key('role ${role.name}'),
      title: role.label,
      leading: const Icon(Icons.alt_route, size: 24),
      description: detail,
      below: Padding(
        padding: const EdgeInsets.only(top: 6),
        child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          if (role.members.isEmpty) Text(text('roles.no_members'), style: Theme.of(context).textTheme.bodySmall?.copyWith(color: scheme.onSurfaceVariant)),
          for (var i = 0; i < role.members.length; i++) _member(context, role, i),
          if (role.nothingLeft != null)
            Padding(
              padding: const EdgeInsets.only(top: 4),
              child: Text(role.nothingLeft!, key: Key('role-nothing-left ${role.name}'), style: TextStyle(color: scheme.error, fontSize: 12.5)),
            ),
        ]),
      ),
      control: Row(mainAxisSize: MainAxisSize.min, children: [
        IconButton(
          key: Key('role-edit ${role.name}'),
          tooltip: text('roles.edit'),
          icon: const Icon(Icons.edit_outlined, size: 20),
          onPressed: () => unawaited(_edit(role)),
        ),
        IconButton(
          key: Key('role-remove ${role.name}'),
          tooltip: text('roles.remove'),
          icon: Icon(Icons.delete_outline, size: 20, color: scheme.error),
          onPressed: () => unawaited(_remove(role)),
        ),
      ]),
    );
  }

  Widget _member(BuildContext context, RoleInfo role, int index) {
    final member = role.members[index];
    final scheme = Theme.of(context).colorScheme;
    final text = AppText.of(context);
    final skip = member.whyNot;
    final (label, color) = member.serving
        ? (text('roles.chip.serving'), scheme.primary)
        : skip == null
            ? (text('roles.chip.available'), scheme.onSurfaceVariant)
            : (
                [skip.why, if (skip.until != null) text('roles.chip.until', {'time': clockTime(DateTime.fromMillisecondsSinceEpoch(skip.until! * 1000))})].join(' · '),
                skip.unavailable ? scheme.error : scheme.tertiary,
              );
    return Padding(
      key: Key('role-member ${role.name} $index'),
      padding: const EdgeInsets.symmetric(vertical: 3),
      child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
        SizedBox(width: 22, child: Text('${index + 1}.', style: Theme.of(context).textTheme.bodySmall)),
        Expanded(child: Text(member.label(agentName: _roles.agentName(member.agent)), overflow: TextOverflow.ellipsis)),
        const SizedBox(width: 8),
        Flexible(
          child: Container(
            key: Key('role-chip ${role.name} $index'),
            padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
            decoration: BoxDecoration(border: Border.all(color: color.withValues(alpha: 0.6)), borderRadius: BorderRadius.circular(10)),
            child: Text(label, style: TextStyle(fontSize: 12, color: color), maxLines: 2, overflow: TextOverflow.ellipsis),
          ),
        ),
      ]),
    );
  }
}

/// One member being edited: its agent and account chosen, its model, effort and profile typed.
class _MemberDraft {
  _MemberDraft(RoleMember? from)
    : agent = from?.agent,
      account = from?.account,
      model = TextEditingController(text: from?.model ?? ''),
      effort = TextEditingController(text: from?.effort ?? ''),
      profile = TextEditingController(text: from?.profile ?? ''),
      priority = from?.priority ?? 0,
      maxConcurrent = from?.maxConcurrent,
      stopPermille = from?.stopPermille;

  String? agent, account;
  final TextEditingController model, effort, profile;

  /// What the dialog does not edit is kept as the host listed it.
  final int priority;
  final int? maxConcurrent, stopPermille;

  void dispose() {
    model.dispose();
    effort.dispose();
    profile.dispose();
  }

  RoleMember member() {
    String? text(TextEditingController each) => each.text.trim().isEmpty ? null : each.text.trim();
    return RoleMember(
      id: '',
      agent: agent ?? '',
      account: account,
      model: text(model),
      effort: text(effort),
      profile: text(profile),
      priority: priority,
      maxConcurrent: maxConcurrent,
      stopPermille: stopPermille,
    );
  }
}

/// Makes a role or changes one: its name (fixed once made), title, strategy, what its models must report, whether a session stays on
/// its member, the handover choice, and its members in the order they are taken. A refusal is shown in the host's own words.
class RoleDialog extends StatefulWidget {
  const RoleDialog({super.key, required this.roles, required this.accounts, this.role, this.guard});

  final RolesController roles;
  final AccountsController accounts;

  /// The role being changed; null makes a new one.
  final RoleInfo? role;

  /// Told whether something differs from what the dialog opened with, and whether the role is being saved.
  final DialogGuard? guard;

  @override
  State<RoleDialog> createState() => _RoleDialogState();
}

class _RoleDialogState extends State<RoleDialog> {
  late final TextEditingController _name = TextEditingController(text: widget.role?.name ?? '');
  late final TextEditingController _title = TextEditingController(text: widget.role?.title ?? '');
  late final TextEditingController _needs = TextEditingController(text: widget.role?.needs.join(', ') ?? '');
  late final TextEditingController _resume = TextEditingController(text: widget.role?.resumePrompt ?? '');
  late final List<String> _chain = List.of(widget.role?.strategy ?? const ['priority']);
  late final Map<String, TextEditingController> _limits = {
    for (final key in _limitKeys)
      if (widget.roles.limits.containsKey(key)) key: TextEditingController(text: _limitText(key)),
  };
  late String _attachUnit = _unitOf(widget.role?.runLimits['attach_bytes'] ?? widget.roles.limits['attach_bytes']?.byDefault ?? _mb);
  late final bool _bytesToo = _attachUnit == 'b';
  late String _handover = widget.role?.handover ?? 'auto';
  late bool _stick = widget.role?.stick ?? true;
  late bool _retry = widget.role?.retryTask ?? false;
  late final List<_MemberDraft> _members = [for (final each in widget.role?.members ?? const <RoleMember>[]) _MemberDraft(each)];
  bool _saving = false;
  String? _problem;
  late final String _opened;

  /// Everything the person can change, as one text: the dialog is dirty when it is not what it opened with.
  String _signature() => [
    _name.text,
    _title.text,
    _needs.text,
    _resume.text,
    _chain.join('>'),
    for (final MapEntry(:key, :value) in _limits.entries) '$key=${value.text}',
    _attachUnit,
    _handover,
    '$_stick',
    '$_retry',
    for (final each in _members) '${each.agent}|${each.account}|${each.model.text}|${each.effort.text}|${each.profile.text}',
  ].join('\u0001');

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
    for (final each in [_name, _title, _needs, _resume, ..._limits.values]) {
      each.dispose();
    }
    for (final each in _members) {
      each.dispose();
    }
    super.dispose();
  }

  /// The agents a member may be: what the app lists, and any a member already names.
  List<RoleAgent> _agents() {
    final listed = widget.roles.agents();
    return [
      ...listed,
      for (final member in _members)
        if (member.agent != null && !listed.any((each) => each.entry == member.agent)) (entry: member.agent!, name: member.agent!),
    ];
  }

  /// The accounts and pools [entry] offers, which a member may name; none means its first.
  List<String> _accountsOf(String entry, String? current) => {
    for (final each in widget.accounts.offeredBy(entry)) each.name,
    for (final each in widget.accounts.poolsOf(entry)) each.name,
    ?current,
  }.toList();

  /// What the limit [key] holds in the role, as the field shows it: empty when the file sets none, whole for the unit it is shown in.
  String _limitText(String key) {
    final held = widget.role?.runLimits[key];
    if (held == null) return '';
    return key == 'attach_bytes' ? '${held ~/ _unitSize(_unitOf(held))}' : '$held';
  }

  /// The strategies that may be first: one that settles ties after it is not, and `round_robin` only when it stands alone.
  List<String> get _firstChoices => [
    for (final each in _strategies)
      if (each == _chain.first || (!_chain.skip(1).contains(each) && (each != 'round_robin' || _chain.length == 1))) each,
  ];

  /// The strategies that may be added to settle ties: none once `round_robin` is last, since nothing comes after it.
  List<String> get _addable => _chain.contains('round_robin') ? const [] : [for (final each in _strategies) if (!_chain.contains(each)) each];

  /// Whether the tie-settling strategy at [at] may move by [by]: not past the first, and never `round_robin` before another.
  bool _movable(int at, int by) {
    final to = at + by;
    if (to < 1 || to >= _chain.length) return false;
    final moved = List.of(_chain);
    moved.insert(to, moved.removeAt(at));
    return !moved.take(moved.length - 1).contains('round_robin');
  }

  void _moveStrategy(int at, int by) => setState(() => _chain.insert(at + by, _chain.removeAt(at)));

  /// The limits as typed, each a whole number the host's bounds allow, or null with [_problem] saying which is not.
  Map<String, int>? _typedLimits() {
    final text = AppText.of(context);
    final typed = <String, int>{
      // A limit the host did not describe is kept as the file has it.
      for (final MapEntry(:key, :value) in (widget.role?.runLimits ?? const <String, int>{}).entries)
        if (!_limits.containsKey(key)) key: value,
    };
    for (final MapEntry(:key, :value) in _limits.entries) {
      final raw = value.text.trim();
      if (raw.isEmpty) continue;
      final label = text('roles.limit.$key');
      final number = RegExp(r'^\d{1,15}$').hasMatch(raw) ? int.parse(raw) : null;
      if (number == null) {
        setState(() => _problem = text('roles.limit_whole', {'limit': label}));
        return null;
      }
      final bytes = key == 'attach_bytes' ? number * _unitSize(_attachUnit) : number;
      final bound = widget.roles.limits[key];
      if (bound != null && (bytes < bound.least || (bound.most != null && bytes > bound.most!))) {
        setState(() => _problem = text('roles.limit_out', {'limit': label, 'range': _range(key, bound)}));
        return null;
      }
      typed[key] = bytes;
    }
    return typed;
  }

  /// What the host's bounds of [key] say in words: at least, at most, or both.
  String _range(String key, RunLimit bound) {
    final text = AppText.of(context);
    String shown(int value) => key == 'attach_bytes' ? _sizeText(value) : '$value';
    final most = bound.most;
    if (most == null) return text('roles.limit_least', {'least': shown(bound.least)});
    // A size of at least one byte says only how large it may be.
    if (key == 'attach_bytes' && bound.least <= 1) return text('roles.limit_most', {'most': shown(most)});
    return text('roles.limit_between', {'least': shown(bound.least), 'most': shown(most)});
  }

  String _sizeText(int bytes) {
    final text = AppText.of(context);
    final unit = _unitOf(bytes);
    return '${bytes ~/ _unitSize(unit)} ${text('roles.unit.$unit')}';
  }

  void _move(int at, int by) => setState(() {
    final to = at + by;
    if (to < 0 || to >= _members.length) return;
    _members.insert(to, _members.removeAt(at));
  });

  void _removeMember(int at) => setState(() => _members.removeAt(at).dispose());

  Future<void> _save() async {
    final text = AppText.of(context);
    final name = _name.text.trim();
    if (!_roleName.hasMatch(name)) {
      setState(() => _problem = text('roles.name_rule'));
      return;
    }
    if (_members.any((each) => each.agent == null || each.agent!.isEmpty)) {
      setState(() => _problem = text('roles.member_needs_agent'));
      return;
    }
    final needs = [for (final each in _needs.text.split(',')) if (each.trim().isNotEmpty) each.trim()];
    final resume = _resume.text.trim();
    final limits = _typedLimits();
    if (limits == null) return;
    setState(() {
      _saving = true;
      _problem = null;
    });
    try {
      await widget.roles.save(RoleInfo(
        name: name,
        title: _title.text.trim(),
        strategy: List.of(_chain),
        needs: needs,
        stick: _stick,
        handover: _handover,
        resumePrompt: resume.isEmpty ? null : resume,
        retryTask: _retry,
        runLimits: limits,
        members: [for (final each in _members) each.member()],
      ));
      if (mounted) Navigator.pop(context);
    } on Object catch (error) {
      if (mounted) {
        setState(() {
          _saving = false;
          _problem = hostWords(error);
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final text = AppText.of(context);
    final muted = Theme.of(context).textTheme.bodySmall?.copyWith(color: scheme.onSurfaceVariant);
    final agents = _agents();
    return ShellDialog(
      key: const Key('role-dialog'),
      title: widget.role == null ? text('roles.add') : text('roles.edit_title', {'role': widget.role!.label}),
      body: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
              TextField(
                key: const Key('role-name'),
                controller: _name,
                enabled: widget.role == null && !_saving,
                decoration: InputDecoration(labelText: text('roles.name'), helperText: text('roles.name_rule')),
              ),
              const SizedBox(height: 8),
              TextField(key: const Key('role-title'), controller: _title, enabled: !_saving, decoration: InputDecoration(labelText: text('roles.title_field'))),
              const SizedBox(height: 12),
              DropdownButtonFormField<String>(
                key: const Key('role-strategy'),
                initialValue: _chain.first,
                isExpanded: true,
                decoration: InputDecoration(labelText: text('roles.strategy')),
                items: [for (final each in _firstChoices) DropdownMenuItem(value: each, child: Text(text('roles.strategy.$each')))],
                onChanged: _saving ? null : (value) => setState(() => _chain[0] = value ?? _chain.first),
              ),
              const SizedBox(height: 8),
              Text(text('roles.strategy_ties'), style: muted),
              if (_chain.length == 1) Padding(padding: const EdgeInsets.only(top: 4), child: Text(text('roles.strategy_none'), style: muted)),
              for (var i = 1; i < _chain.length; i++) _tieRow(context, i),
              Align(
                alignment: Alignment.centerLeft,
                child: PopupMenuButton<String>(
                  key: const Key('role-strategy-add'),
                  enabled: !_saving && _addable.isNotEmpty,
                  tooltip: text('roles.strategy_add'),
                  onSelected: (value) => setState(() => _chain.add(value)),
                  itemBuilder: (_) => [
                    for (final each in _addable) PopupMenuItem(key: Key('role-strategy-add $each'), value: each, child: Text(text('roles.strategy.$each'))),
                  ],
                  child: Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 10),
                    child: Row(mainAxisSize: MainAxisSize.min, children: [
                      Icon(Icons.add, size: 18, color: _saving || _addable.isEmpty ? scheme.onSurface.withValues(alpha: 0.38) : scheme.primary),
                      const SizedBox(width: 8),
                      Flexible(
                        child: Text(
                          text('roles.strategy_add'),
                          style: TextStyle(color: _saving || _addable.isEmpty ? scheme.onSurface.withValues(alpha: 0.38) : scheme.primary),
                        ),
                      ),
                    ]),
                  ),
                ),
              ),
              Text(text('roles.strategy_rr_help'), style: muted),
              const SizedBox(height: 8),
              TextField(
                key: const Key('role-needs'),
                controller: _needs,
                enabled: !_saving,
                decoration: InputDecoration(labelText: text('roles.needs'), helperText: text('roles.needs_help')),
              ),
              SwitchListTile(
                key: const Key('role-stick'),
                contentPadding: EdgeInsets.zero,
                title: Text(text('roles.stick')),
                subtitle: Text(text('roles.stick_help')),
                value: _stick,
                onChanged: _saving ? null : (value) => setState(() => _stick = value),
              ),
              DropdownButtonFormField<String>(
                key: const Key('role-handover'),
                initialValue: _handover,
                isExpanded: true,
                decoration: InputDecoration(labelText: text('roles.handover'), helperText: text('roles.handover_help')),
                items: [
                  for (final each in const ['auto', 'ask']) DropdownMenuItem(value: each, child: Text(text('roles.handover.$each'))),
                ],
                onChanged: _saving ? null : (value) => setState(() => _handover = value ?? _handover),
              ),
              const SizedBox(height: 8),
              TextField(
                key: const Key('role-resume'),
                controller: _resume,
                enabled: !_saving,
                decoration: InputDecoration(labelText: text('roles.resume'), helperText: text('roles.resume_help')),
              ),
              SwitchListTile(
                key: const Key('role-retry'),
                contentPadding: EdgeInsets.zero,
                title: Text(text('roles.retry')),
                subtitle: Text(text('roles.retry_help')),
                value: _retry,
                onChanged: _saving ? null : (value) => setState(() => _retry = value),
              ),
              if (_limits.isNotEmpty) ...[
                const SizedBox(height: 8),
                Text(text('roles.runs'), style: Theme.of(context).textTheme.titleSmall),
                const SizedBox(height: 2),
                Text(text('roles.runs_help'), style: muted),
                const SizedBox(height: 8),
                _runsFields(context),
              ],
              const SizedBox(height: 8),
              Text(text('roles.members'), style: muted),
              for (var i = 0; i < _members.length; i++) _memberEditor(context, i, agents),
              Align(
                alignment: Alignment.centerLeft,
                child: TextButton.icon(
                  key: const Key('role-add-member'),
                  onPressed: _saving ? null : () => setState(() => _members.add(_MemberDraft(null)..agent = agents.firstOrNull?.entry)),
                  icon: const Icon(Icons.add, size: 18),
                  label: Text(text('roles.add_member')),
                ),
              ),
              if (_problem case final problem?)
                Padding(padding: const EdgeInsets.only(top: 10), child: Text(problem, key: const Key('role-problem'), style: TextStyle(color: scheme.error))),
            ]),
      actions: [
        TextButton(key: const Key('role-cancel'), onPressed: _saving ? null : () => Navigator.pop(context), child: Text(text('roles.cancel'))),
        FilledButton(key: const Key('role-save'), onPressed: _saving ? null : () => unawaited(_save()), child: Text(text('roles.save'))),
      ],
    );
  }

  Widget _tieRow(BuildContext context, int at) {
    final text = AppText.of(context);
    final scheme = Theme.of(context).colorScheme;
    final name = text('roles.strategy.${_chain[at]}');
    return Padding(
      key: Key('role-strategy-row $at'),
      padding: const EdgeInsets.only(top: 2),
      child: Row(children: [
        Expanded(child: Text('$at. $name')),
        IconButton(
          key: Key('role-strategy-up $at'),
          tooltip: text('roles.earlier'),
          icon: const Icon(Icons.arrow_upward, size: 18),
          onPressed: _saving || !_movable(at, -1) ? null : () => _moveStrategy(at, -1),
        ),
        IconButton(
          key: Key('role-strategy-down $at'),
          tooltip: text('roles.later'),
          icon: const Icon(Icons.arrow_downward, size: 18),
          onPressed: _saving || !_movable(at, 1) ? null : () => _moveStrategy(at, 1),
        ),
        IconButton(
          key: Key('role-strategy-remove $at'),
          tooltip: text('roles.strategy_remove'),
          icon: Icon(Icons.delete_outline, size: 18, color: scheme.error),
          onPressed: _saving ? null : () => setState(() => _chain.removeAt(at)),
        ),
      ]),
    );
  }

  /// A field for each limit of the role's runs the host described: empty means the host's own value, which the field shows as its hint.
  Widget _runsFields(BuildContext context) {
    final text = AppText.of(context);
    return LayoutBuilder(builder: (context, box) {
      // Two fields side by side where they fit, one under another where they do not.
      final width = box.maxWidth < 420 ? box.maxWidth : (box.maxWidth - 8) / 2;
      Widget field(String key) {
        final bound = widget.roles.limits[key]!;
        final size = key == 'attach_bytes';
        final unit = size ? _unitSize(_attachUnit) : 1;
        final help = [
          text('roles.limit_default', {'default': size ? _sizeText(bound.byDefault) : '${bound.byDefault}'}),
          if (key == 'max_asks') text('roles.max_asks_zero') else text(bound.most == null ? 'roles.limit_least' : 'roles.limit_most', {'least': size ? _sizeText(bound.least) : '${bound.least}', 'most': size ? _sizeText(bound.most ?? 0) : '${bound.most ?? 0}'}),
        ].join('; ');
        final input = TextField(
          key: Key('role-limit $key'),
          controller: _limits[key],
          enabled: !_saving,
          keyboardType: TextInputType.number,
          inputFormatters: [FilteringTextInputFormatter.digitsOnly],
          decoration: InputDecoration(
            labelText: text('roles.limit.$key'),
            hintText: bound.byDefault % unit == 0 ? '${bound.byDefault ~/ unit}' : null,
            helperText: help,
            helperMaxLines: 3,
            floatingLabelBehavior: FloatingLabelBehavior.always,
          ),
        );
        if (!size) return SizedBox(width: width, child: input);
        return SizedBox(
          width: width,
          child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Expanded(child: input),
            const SizedBox(width: 8),
            SizedBox(
              width: 92,
              child: DropdownButtonFormField<String>(
                key: const Key('role-limit-unit'),
                initialValue: _attachUnit,
                isExpanded: true,
                decoration: InputDecoration(labelText: text('roles.unit'), floatingLabelBehavior: FloatingLabelBehavior.always),
                items: [
                  for (final each in [if (_bytesToo) 'b', 'kb', 'mb']) DropdownMenuItem(value: each, child: Text(text('roles.unit.$each'))),
                ],
                onChanged: _saving ? null : (value) => setState(() => _attachUnit = value ?? _attachUnit),
              ),
            ),
          ]),
        );
      }

      return Wrap(spacing: 8, runSpacing: 12, children: [for (final key in _limitKeys) if (_limits.containsKey(key)) field(key)]);
    });
  }

  Widget _memberEditor(BuildContext context, int at, List<RoleAgent> agents) {
    final member = _members[at];
    final text = AppText.of(context);
    final scheme = Theme.of(context).colorScheme;
    final entry = member.agent;
    final accounts = entry == null ? const <String>[] : _accountsOf(entry, member.account);
    return Container(
      key: Key('role-member-editor $at'),
      margin: const EdgeInsets.only(top: 8),
      padding: const EdgeInsets.all(10),
      decoration: BoxDecoration(border: Border.all(color: scheme.outlineVariant), borderRadius: BorderRadius.circular(8)),
      child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        Row(children: [
          Expanded(child: Text(text('roles.member_n', {'n': at + 1}), style: Theme.of(context).textTheme.labelMedium)),
          IconButton(
            key: Key('role-member-up $at'),
            tooltip: text('roles.earlier'),
            icon: const Icon(Icons.arrow_upward, size: 18),
            onPressed: _saving || at == 0 ? null : () => _move(at, -1),
          ),
          IconButton(
            key: Key('role-member-down $at'),
            tooltip: text('roles.later'),
            icon: const Icon(Icons.arrow_downward, size: 18),
            onPressed: _saving || at == _members.length - 1 ? null : () => _move(at, 1),
          ),
          IconButton(
            key: Key('role-member-remove $at'),
            tooltip: text('roles.remove_member'),
            icon: Icon(Icons.delete_outline, size: 18, color: scheme.error),
            onPressed: _saving ? null : () => _removeMember(at),
          ),
        ]),
        DropdownButtonFormField<String>(
          key: ValueKey('role-member-agent $at ${member.agent}'),
          initialValue: agents.any((each) => each.entry == member.agent) ? member.agent : null,
          isExpanded: true,
          decoration: InputDecoration(labelText: text('roles.agent'), isDense: true),
          items: [for (final each in agents) DropdownMenuItem(value: each.entry, child: Text(each.name, overflow: TextOverflow.ellipsis))],
          onChanged: _saving
              ? null
              : (value) => setState(() {
                  member
                    ..agent = value
                    ..account = null;
                }),
        ),
        const SizedBox(height: 8),
        DropdownButtonFormField<String>(
          key: ValueKey('role-member-account $at ${member.agent} ${member.account}'),
          initialValue: member.account ?? '',
          isExpanded: true,
          decoration: InputDecoration(labelText: text('roles.account'), isDense: true),
          items: [
            DropdownMenuItem(value: '', child: Text(text('roles.account_first'))),
            for (final each in accounts) DropdownMenuItem(value: each, child: Text(each, overflow: TextOverflow.ellipsis)),
          ],
          onChanged: _saving ? null : (value) => setState(() => member.account = value == null || value.isEmpty ? null : value),
        ),
        const SizedBox(height: 8),
        LayoutBuilder(builder: (context, box) {
          // Three fields side by side where they fit, one under another where they do not.
          final width = box.maxWidth < 420 ? box.maxWidth : (box.maxWidth - 16) / 3;
          Widget field(Key key, TextEditingController controller, String label) => SizedBox(
            width: width,
            child: TextField(key: key, controller: controller, enabled: !_saving, decoration: InputDecoration(labelText: label, isDense: true)),
          );
          return Wrap(spacing: 8, runSpacing: 8, children: [
            field(Key('role-member-model $at'), member.model, text('roles.model')),
            field(Key('role-member-effort $at'), member.effort, text('roles.effort')),
            field(Key('role-member-profile $at'), member.profile, text('roles.profile')),
          ]);
        }),
      ]),
    );
  }
}
