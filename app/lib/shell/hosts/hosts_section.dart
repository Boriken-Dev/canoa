import 'dart:async';

import 'package:caney/shell.dart' show SidePane, SideRow;
import 'package:coqui_acp/page.dart' show AcpPage;
import 'package:flutter/services.dart' show Clipboard, ClipboardData;
import 'package:material_ui/material_ui.dart';

import '../../brand.dart';
import '../../config/connection.dart';
import '../../connect_dialog.dart' show showAddConnectionDialog;
import '../../desktop/control_client.dart' show hostWords;
import '../../l10n/app_text.dart';
import '../../selectable.dart';
import '../../theme/look.dart';
import '../confirm_remove.dart';
import 'environment_dialog.dart';
import 'environments.dart';
import 'host_status.dart';
import 'hosts_controller.dart';
import 'start_session_dialog.dart';

Color _stateColor(BuildContext context, HostState state) => switch (state) {
  HostState.online => context.look.success,
  HostState.offline || HostState.changed || HostState.refused => Theme.of(context).colorScheme.error,
  HostState.checking || HostState.unchecked => Theme.of(context).colorScheme.outline,
};

Color _environmentColor(BuildContext context, EnvironmentState state) => switch (state) {
  EnvironmentState.ready => context.look.success,
  EnvironmentState.waiting => Theme.of(context).colorScheme.tertiary,
  EnvironmentState.down => Theme.of(context).colorScheme.error,
};

String _environmentState(AppText text, EnvironmentState state) => text('hosts.env.state.${state.name}');

IconData _iconOf(HostItem item) => switch (item.kind) {
  HostItemKind.local => Icons.computer_outlined,
  HostItemKind.served => Icons.dns_outlined,
  HostItemKind.saved => item.connection!.kind == ConnectionKind.canoa ? Icons.lan_outlined : Icons.link_rounded,
  HostItemKind.environment => item.environment!.here ? Icons.computer_outlined : Icons.hub_outlined,
};

Future<void> _openAdd(BuildContext context, HostsController controller) =>
    controller.addDialog?.call(context) ??
    showAddConnectionDialog(context, onAdd: controller.add, nearby: controller.nearby);

/// The Hosts section's index: every execution target the person can use. Local first, the host that served this page, then the
/// connections saved, each with its kind and where it stands, and Add.
class HostsIndex extends StatefulWidget {
  const HostsIndex({super.key, required this.controller});

  final HostsController controller;

  @override
  State<HostsIndex> createState() => _HostsIndexState();
}

class _HostsIndexState extends State<HostsIndex> {
  HostsController get controller => widget.controller;

  @override
  void initState() {
    super.initState();
    // A Canoa host is read from the list it serves the first time the section is shown; nothing is connected to.
    scheduleMicrotask(controller.lookAtHosts);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: controller,
    builder: (context, _) {
      final items = controller.items;
      final selected = controller.selected;
      final scheme = Theme.of(context).colorScheme;
      final text = AppText.of(context);
      final environments = controller.environments;
      return SidePane(
        title: 'Hosts',
        trailing: Row(mainAxisSize: MainAxisSize.min, children: [
          if (environments != null)
            IconButton(
              key: const ValueKey('hosts-add-environment'),
              tooltip: text('hosts.env.add'),
              icon: const Icon(Icons.add_box_outlined),
              onPressed: controller.canSave && environments.kinds.isNotEmpty
                  ? () => unawaited(showEnvironmentDialog(context, environments))
                  : null,
            ),
          IconButton(
            key: const ValueKey('hosts-add'),
            tooltip: 'Add connection',
            icon: const Icon(Icons.add),
            onPressed: controller.canSave ? () => unawaited(_openAdd(context, controller)) : null,
          ),
        ]),
        body: items.isEmpty
            ? const Padding(padding: EdgeInsets.all(18), child: Text('No host yet. Add a connection to a ${Brand.name} host or an agent elsewhere.'))
            : ListView(children: [
                // Two groups where the host can say its environments: where Canoa runs, and where agents work.
                if (environments != null) _GroupHeader(key: const ValueKey('hosts-group-hosts'), text('hosts.group.hosts', {'brand': Brand.name})),
                for (final item in controller.hostItems) _hostRow(context, scheme, item, item.id == selected?.id),
                if (environments != null) ...[
                  _GroupHeader(key: const ValueKey('hosts-group-environments'), text('hosts.group.environments')),
                  if (environments.problem != null)
                    Padding(padding: const EdgeInsets.fromLTRB(18, 4, 18, 8), child: Text(environments.problem!, key: const ValueKey('hosts-environments-problem'))),
                  for (final item in controller.environmentItems) _environmentRow(context, scheme, text, item, item.id == selected?.id),
                ],
              ]),
        footer: controller.browserProvider != null && controller.useBrowserAgents != null ? _BrowserAgents(controller: controller) : null,
      );
    },
  );

  Widget _environmentRow(BuildContext context, ColorScheme scheme, AppText text, HostItem item, bool selected) {
    final row = item.environment!;
    return SideRow(
      key: ValueKey('host-row ${item.id}'),
      leading: Icon(_iconOf(item), size: 20, color: scheme.onSurfaceVariant),
      title: row.name,
      subtitle: row.here ? text('hosts.env.here_kind') : row.title,
      selected: selected,
      onTap: () => controller.select(item.id),
      trailing: [
        if (controller.openEnvironmentShell != null && row.canOpenShell)
          IconButton(
            key: ValueKey('host-shell ${item.id}'),
            tooltip: text('hosts.env.shell_in', {'name': row.name}),
            visualDensity: VisualDensity.compact,
            iconSize: 18,
            icon: const Icon(Icons.terminal),
            onPressed: () => controller.openEnvironmentShell!(row),
          ),
        Tooltip(
          message: _environmentState(text, row.state),
          child: Icon(Icons.circle, size: 10, color: _environmentColor(context, row.state)),
        ),
      ],
    );
  }

  Widget _hostRow(BuildContext context, ColorScheme scheme, HostItem item, bool selected) {
    final status = item.kind == HostItemKind.saved ? controller.statusOf(item) : null;
    return SideRow(
      key: ValueKey('host-row ${item.id}'),
      leading: Icon(_iconOf(item), size: 20, color: scheme.onSurfaceVariant),
      title: item.name,
      subtitle: item.kindLabel,
      selected: selected,
      onTap: () => controller.select(item.id),
      trailing: [
        if (controller.openShell != null && (controller.hasShell?.call(item) ?? false))
          IconButton(
            key: ValueKey('host-shell ${item.id}'),
            tooltip: 'Open a shell on ${item.name}',
            visualDensity: VisualDensity.compact,
            iconSize: 18,
            icon: const Icon(Icons.terminal),
            onPressed: () => controller.openShell!(item),
          ),
        if (status != null)
          Tooltip(
            message: status.state.label,
            child: Icon(Icons.circle, size: 10, color: _stateColor(context, status.state)),
          ),
      ],
    );
  }
}

/// The title of a group of rows in the index.
class _GroupHeader extends StatelessWidget {
  const _GroupHeader(this.title, {super.key});

  final String title;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(18, 12, 18, 4),
    child: Text(title, style: Theme.of(context).textTheme.labelMedium?.copyWith(color: Theme.of(context).colorScheme.onSurfaceVariant)),
  );
}

/// Opens the agents the browser's provider holds, as the extension's panel did from the Connect dialog.
class _BrowserAgents extends StatelessWidget {
  const _BrowserAgents({required this.controller});

  final HostsController controller;

  Future<void> _use(BuildContext context, AcpPage acp) async {
    final asked = await showSelectableDialog<String>(context: context, builder: (_) => const _WorkspaceDialog());
    if (asked == null || asked.isEmpty || !context.mounted) return;
    try {
      await controller.useBrowserAgents!(acp, cwd: asked, title: '');
    } on Object catch (error) {
      if (context.mounted) ScaffoldMessenger.maybeOf(context)?.showSnackBar(SnackBar(content: Text('Connection refused: $error')));
    }
  }

  @override
  Widget build(BuildContext context) => FutureBuilder(
    future: controller.browserProvider,
    builder: (context, snapshot) {
      final acp = snapshot.data;
      if (acp == null) return const SizedBox.shrink();
      return Padding(
        padding: const EdgeInsets.all(12),
        child: OutlinedButton.icon(
          key: const ValueKey('hosts-browser-agents'),
          onPressed: () => unawaited(_use(context, acp)),
          icon: const Icon(Icons.extension_rounded),
          label: const Text('Use an agent from this browser'),
        ),
      );
    },
  );
}

/// The chosen host's overview: where it stands, its identity and the trust in it, the agents it serves and what it says it can do.
/// Local also holds Hosting, which is what the host does for browsers.
class HostsOverview extends StatelessWidget {
  const HostsOverview({super.key, required this.controller, this.localDetail, this.servedDetail});

  final HostsController controller;

  /// What Local's overview adds under its facts: Hosting.
  final WidgetBuilder? localDetail;

  /// What the overview of the host that served this page adds, when this key may host: the same Hosting, on that host.
  final WidgetBuilder? servedDetail;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: controller,
    builder: (context, _) {
      final item = controller.selected;
      return Align(
        alignment: Alignment.topCenter,
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 760),
          child: item == null
              ? Center(
                  child: Column(mainAxisSize: MainAxisSize.min, children: [
                    const Text('Nothing to show: no host is listed.', key: ValueKey('host-empty')),
                    const SizedBox(height: 12),
                    if (controller.canSave)
                      FilledButton(onPressed: () => unawaited(_openAdd(context, controller)), child: const Text('Add connection')),
                  ]),
                )
              : ListView(
                  key: ValueKey('host-overview ${item.id}'),
                  padding: const EdgeInsets.fromLTRB(16, 16, 16, 32),
                  children: [
                    ...switch (item.kind) {
                      HostItemKind.environment => _environment(context, item.environment!),
                      HostItemKind.saved => _saved(context, item.connection!),
                      HostItemKind.local => _own(context, item, controller.local!(), 'This computer: the machine ${Brand.name} UI runs on, and the host inside it.'),
                      HostItemKind.served => _own(
                        context,
                        item,
                        controller.servedSummary?.call() ?? const HostSummary(state: 'Serving this page'),
                        'The host that served this page: this page reaches everything through it, and it is not Local.',
                      ),
                    },
                    if (switch (item.kind) {
                      HostItemKind.local => localDetail,
                      HostItemKind.served => servedDetail,
                      HostItemKind.saved || HostItemKind.environment => null,
                    }
                        case final detail?) ...[
                      const SizedBox(height: 24),
                      Text('Hosting', style: Theme.of(context).textTheme.titleMedium),
                      const SizedBox(height: 8),
                      detail(context),
                    ],
                  ],
                ),
        ),
      );
    },
  );

  Widget _title(BuildContext context, HostItem item, {Widget? trailing}) => Row(children: [
    Icon(_iconOf(item), size: 28),
    const SizedBox(width: 12),
    Expanded(child: Text(item.name, style: Theme.of(context).textTheme.headlineSmall)),
    ?trailing,
  ]);

  Widget _block(BuildContext context, String title, List<Widget> children, {Key? key}) => Padding(
    key: key,
    padding: const EdgeInsets.only(top: 20),
    child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
      Text(title, style: Theme.of(context).textTheme.titleSmall),
      const SizedBox(height: 6),
      ...children,
    ]),
  );

  Widget _list(BuildContext context, List<String> names, String none, {Key? key}) => names.isEmpty
      ? Text(none, key: key)
      : Column(key: key, crossAxisAlignment: CrossAxisAlignment.start, children: [
          for (final name in names) Padding(padding: const EdgeInsets.symmetric(vertical: 2), child: Text(name)),
        ]);

  Widget _id(BuildContext context, String? peer, String? method) => peer == null
      ? const Text('Not known yet.')
      : SelectableText('$peer${method == null || method.isEmpty ? '' : '\nProves by $method'}', style: const TextStyle(fontFamily: 'monospace'));

  List<Widget> _own(BuildContext context, HostItem item, HostSummary summary, String blurb) => [
    _title(context, item, trailing: Chip(label: Text(summary.state), key: const ValueKey('host-state'))),
    const SizedBox(height: 4),
    Text(blurb),
    if (summary.problem != null) Padding(padding: const EdgeInsets.only(top: 8), child: Text(summary.problem!)),
    _block(context, 'Identity and trust', [
      _id(context, summary.peer, summary.method),
      const SizedBox(height: 4),
      const Text('This is the id browsers and other machines pin. Keys are paired and removed under Hosting.'),
    ], key: const ValueKey('host-identity')),
    _block(context, 'Served agents', [_list(context, summary.agents, 'It serves none.', key: const ValueKey('host-agents'))]),
    _block(context, 'Capabilities', [
      _list(context, summary.capabilities, 'None reported: the host has not said what this app may use.', key: const ValueKey('host-capabilities')),
    ]),
  ];

  /// The chosen environment: whether it answers, what it offers, the agents that run in it, and, for one that waits for its operator
  /// to approve this host, the host's own words on how.
  List<Widget> _environment(BuildContext context, EnvironmentRow row) {
    final text = AppText.of(context);
    final item = HostItem.environment(row);
    final environments = controller.environments!;
    final shell = controller.openEnvironmentShell;
    String offer(String name) => switch (name) {
      'exec' => text('hosts.env.offer.exec'),
      'terminal' => text('hosts.env.offer.terminal'),
      'fs.read' => text('hosts.env.offer.fs_read'),
      'fs.write' => text('hosts.env.offer.fs_write'),
      'fs.list' => text('hosts.env.offer.fs_list'),
      _ => name,
    };
    return [
      _title(context, item, trailing: Chip(
        key: const ValueKey('host-state'),
        avatar: Icon(Icons.circle, size: 10, color: _environmentColor(context, row.state)),
        label: Text(_environmentState(text, row.state)),
      )),
      const SizedBox(height: 4),
      Text(row.here ? text('hosts.env.here_blurb') : text('hosts.env.blurb', {'kind': row.kind, 'title': row.title})),
      if (row.state == EnvironmentState.waiting && row.approval != null)
        _approval(context, row.approval!)
      else if (row.state == EnvironmentState.waiting)
        Padding(
          padding: const EdgeInsets.only(top: 6),
          child: Column(key: const ValueKey('host-approve'), crossAxisAlignment: CrossAxisAlignment.start, children: [
            Text(text('hosts.env.waiting_help')),
            if (row.detail != null) Padding(padding: const EdgeInsets.only(top: 4), child: SelectableText(row.detail!, key: const ValueKey('host-detail'))),
          ]),
        )
      else if (row.detail != null)
        Padding(padding: const EdgeInsets.only(top: 6), child: Text(row.detail!, key: const ValueKey('host-detail'))),
      if (!row.active) Padding(padding: const EdgeInsets.only(top: 6), child: Text(text('hosts.env.pending'), key: const ValueKey('host-pending'))),
      const SizedBox(height: 12),
      Wrap(spacing: 8, runSpacing: 8, children: [
        OutlinedButton.icon(
          key: const ValueKey('host-reconnect'),
          onPressed: () => unawaited(environments.refresh()),
          icon: const Icon(Icons.refresh),
          label: Text(text('hosts.env.check')),
        ),
        if (shell != null && row.canOpenShell)
          FilledButton.icon(
            key: const ValueKey('host-environment-shell'),
            onPressed: () => shell(row),
            icon: const Icon(Icons.terminal),
            label: Text(text('hosts.env.shell')),
          ),
        if (!row.here) ...[
          OutlinedButton(
            key: const ValueKey('host-edit'),
            onPressed: controller.canSave ? () => unawaited(showEnvironmentDialog(context, environments, row: row)) : null,
            child: Text(text('hosts.env.edit')),
          ),
          OutlinedButton(
            key: const ValueKey('host-remove'),
            onPressed: controller.canSave ? () => unawaited(_removeEnvironment(context, row)) : null,
            child: Text(text('common.remove')),
          ),
        ],
      ]),
      _block(context, text('hosts.env.facts'), [
        if (row.os.isNotEmpty) Text('${row.os} ${row.arch}'.trim(), key: const ValueKey('host-system')),
        Text(row.local ? text('hosts.env.shares_files') : text('hosts.env.other_files')),
      ]),
      _block(context, text('hosts.env.offers'), [
        _list(context, [for (final name in row.offers) offer(name)], text('hosts.env.offers_none'), key: const ValueKey('host-offers')),
      ]),
      _block(context, text('hosts.env.agents'), [
        _list(context, row.agents, text('hosts.env.agents_none'), key: const ValueKey('host-agents')),
      ]),
    ];
  }

  /// What approves this host in a waiting environment: the id it knows this host by and the command, with a button that copies it, and
  /// who runs it where.
  Widget _approval(BuildContext context, EnvironmentApproval approval) {
    final text = AppText.of(context);
    const mono = TextStyle(fontFamily: 'monospace');
    return Padding(
      padding: const EdgeInsets.only(top: 6),
      child: Column(key: const ValueKey('host-approve'), crossAxisAlignment: CrossAxisAlignment.start, children: [
        Text(text('hosts.env.approve.note')),
        const SizedBox(height: 8),
        Text(text('hosts.env.approve.client')),
        SelectableText(approval.client, key: const ValueKey('host-approve-client'), style: mono),
        if (approval.allow.isNotEmpty) ...[
          const SizedBox(height: 8),
          Text(text('hosts.env.approve.allow', {'allow': approval.allow.join(', ')}), key: const ValueKey('host-approve-allow')),
        ],
        const SizedBox(height: 8),
        Text(text('hosts.env.approve.command')),
        Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Expanded(child: SelectableText(approval.command, key: const ValueKey('host-approve-command'), style: mono)),
          IconButton(
            key: const ValueKey('host-approve-copy'),
            tooltip: text('hosts.env.approve.copy'),
            icon: const Icon(Icons.copy),
            onPressed: () => unawaited(Clipboard.setData(ClipboardData(text: approval.command))),
          ),
        ]),
      ]),
    );
  }

  Future<void> _removeEnvironment(BuildContext context, EnvironmentRow row) async {
    final text = AppText.of(context);
    if (await confirmRemoval(
      context,
      title: text('hosts.env.remove_title', {'name': row.name}),
      content: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
        Text(text('hosts.env.remove_note')),
        if (row.agents.isNotEmpty) ...[
          const SizedBox(height: 12),
          Text(text('hosts.env.remove_agents', {'agents': row.agents.join(', ')}), key: const ValueKey('remove-agents')),
        ],
      ]),
      confirmLabel: text('common.remove'),
      cancelLabel: text('common.cancel'),
      dialogKey: null,
      cancelKey: null,
      confirmKey: const ValueKey('remove-confirm'),
      selectable: true,
    )) {
      try {
        await controller.environments!.remove(row.name);
      } on Object catch (error) {
        if (context.mounted) ScaffoldMessenger.maybeOf(context)?.showSnackBar(SnackBar(content: Text(hostWords(error))));
      }
    }
  }

  List<Widget> _saved(BuildContext context, Connection connection) {
    final item = HostItem.saved(connection);
    final status = controller.statusOf(item);
    final host = connection.kind == ConnectionKind.canoa;
    final canStart = controller.start != null;
    return [
      _title(context, item, trailing: Chip(
        key: const ValueKey('host-state'),
        avatar: Icon(Icons.circle, size: 10, color: _stateColor(context, status.state)),
        label: Text(status.state.label),
      )),
      const SizedBox(height: 4),
      Text('${connection.kind.label} at ${connection.address}'),
      if (status.detail != null) Padding(padding: const EdgeInsets.only(top: 6), child: Text(status.detail!, key: const ValueKey('host-detail'))),
      const SizedBox(height: 12),
      Wrap(spacing: 8, runSpacing: 8, children: [
        FilledButton.icon(
          key: const ValueKey('host-new-session'),
          onPressed: canStart ? () => unawaited(_start(context, connection, status)) : null,
          icon: const Icon(Icons.add_comment_outlined),
          label: const Text('New session'),
        ),
        OutlinedButton.icon(
          key: const ValueKey('host-reconnect'),
          onPressed: status.state == HostState.checking ? null : () => unawaited(controller.check(connection)),
          icon: const Icon(Icons.refresh),
          label: Text(status.state == HostState.unchecked && !host ? 'Check' : 'Reconnect'),
        ),
        OutlinedButton(
          key: const ValueKey('host-rename'),
          onPressed: controller.canSave ? () => unawaited(_rename(context, connection)) : null,
          child: const Text('Rename'),
        ),
        OutlinedButton(
          key: const ValueKey('host-remove'),
          onPressed: controller.canSave ? () => unawaited(_remove(context, connection)) : null,
          child: const Text('Remove'),
        ),
      ]),
      _block(context, 'Identity and trust', [
        _id(context, connection.peer, connection.method),
        const SizedBox(height: 4),
        Text(
          status.state == HostState.changed
              ? 'It says it holds ${status.peer}: not the id pinned here, so this app will not connect.'
              : 'Pinned. This app connects only when the other end proves it holds this id; what a host lists of itself is its claim.',
        ),
      ], key: const ValueKey('host-identity')),
      _block(context, 'Served agents', [
        host
            ? _list(
                context,
                [for (final agent in status.agents) agent.name],
                status.state == HostState.online ? 'It lists no agent.' : 'Read when the host answers.',
                key: const ValueKey('host-agents'),
              )
            : const Text('A direct endpoint is the agent: it lists none.', key: ValueKey('host-agents')),
      ]),
      _block(context, 'Capabilities', [
        host
            ? _list(
                context,
                status.capabilities,
                status.state == HostState.online ? 'None reported.' : 'Read from the host when it answers; nothing is assumed.',
                key: const ValueKey('host-capabilities'),
              )
            : const Text(
                'A session and nothing else: no folder browsing, files or management. Type the workspace as a path on that machine.',
                key: ValueKey('host-capabilities'),
              ),
      ]),
    ];
  }

  Future<void> _start(BuildContext context, Connection connection, HostStatus status) async {
    final target = await showStartSessionDialog(context, connection: connection, status: status);
    if (target == null || !context.mounted) return;
    try {
      await controller.start!(target);
    } on Object catch (error) {
      if (context.mounted) ScaffoldMessenger.maybeOf(context)?.showSnackBar(SnackBar(content: Text('Connection refused: $error')));
    }
  }

  Future<void> _rename(BuildContext context, Connection connection) =>
      showSelectableDialog<void>(context: context, builder: (_) => _RenameDialog(controller: controller, connection: connection));

  Future<void> _remove(BuildContext context, Connection connection) async {
    final affected = controller.sessionsOn(connection);
    if (await confirmRemoval(
      context,
      title: 'Remove ${connection.name}?',
      content: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
        const Text('Only this app\'s record of it goes. Nothing is stopped on the other end, and its key stays paired there.'),
        const SizedBox(height: 12),
        if (affected.isEmpty)
          const Text('No session of yours is on it.', key: ValueKey('remove-sessions'))
        else
          Column(key: const ValueKey('remove-sessions'), crossAxisAlignment: CrossAxisAlignment.start, children: [
            Text('${affected.length == 1 ? 'This session is' : 'These ${affected.length} sessions are'} on it and cannot continue once it is gone:'),
            for (final session in affected) Padding(padding: const EdgeInsets.only(top: 4), child: Text(session.title)),
          ]),
      ]),
      cancelLabel: 'Cancel',
      dialogKey: null,
      cancelKey: null,
      confirmKey: const ValueKey('remove-confirm'),
      selectable: true,
    )) {
      await controller.remove(connection);
    }
  }
}

/// Asks for the workspace the browser's agents work in.
class _WorkspaceDialog extends StatefulWidget {
  const _WorkspaceDialog();

  @override
  State<_WorkspaceDialog> createState() => _WorkspaceDialogState();
}

class _WorkspaceDialogState extends State<_WorkspaceDialog> {
  final cwd = TextEditingController(text: '/');

  @override
  void dispose() {
    cwd.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: const Text('Use an agent from this browser'),
    content: TextField(controller: cwd, decoration: const InputDecoration(labelText: 'Workspace (absolute path)')),
    actions: [
      TextButton(onPressed: () => Navigator.of(context).pop(), child: const Text('Cancel')),
      FilledButton(onPressed: () => Navigator.of(context).pop(cwd.text.trim()), child: const Text('Use')),
    ],
  );
}

/// Renames a saved connection, saying why a name cannot be taken.
class _RenameDialog extends StatefulWidget {
  const _RenameDialog({required this.controller, required this.connection});

  final HostsController controller;
  final Connection connection;

  @override
  State<_RenameDialog> createState() => _RenameDialogState();
}

class _RenameDialogState extends State<_RenameDialog> {
  late final field = TextEditingController(text: widget.connection.name);
  String? problem;

  @override
  void dispose() {
    field.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    try {
      await widget.controller.rename(widget.connection, field.text.trim());
      if (mounted) Navigator.of(context).pop();
    } on FormatException catch (error) {
      if (mounted) setState(() => problem = error.message);
    } on Object catch (error) {
      if (mounted) setState(() => problem = '$error');
    }
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: const Text('Rename connection'),
    content: Column(mainAxisSize: MainAxisSize.min, children: [
      TextField(key: const ValueKey('rename-field'), controller: field, autofocus: true, decoration: const InputDecoration(labelText: 'Name')),
      if (problem != null) Padding(padding: const EdgeInsets.only(top: 8), child: Text(problem!, key: const ValueKey('rename-problem'))),
    ]),
    actions: [
      TextButton(onPressed: () => Navigator.of(context).pop(), child: const Text('Cancel')),
      FilledButton(key: const ValueKey('rename-save'), onPressed: _save, child: const Text('Rename')),
    ],
  );
}
