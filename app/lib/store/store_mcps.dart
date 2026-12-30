import 'dart:async';

import 'package:caney/shell.dart' show ShellNotices, confirmRemoval;
import 'package:caney/text.dart' show showHidden;
import 'package:material_ui/material_ui.dart';

import '../brand.dart';
import '../l10n/app_text.dart';

import '../loadout/loadout_controller.dart';
import '../loadout/mcp_registry.dart';
import '../profile/profile.dart';
import '../selectable.dart';
import 'entry_details.dart';
import 'overlay_page.dart' show oneLine;
import 'store_cards.dart';
import 'store_view.dart';

/// The MCPs type: the MCP servers the profile defines, and the servers a registry lists.
///
/// A registry is the MCP Registry's API (modelcontextprotocol/registry): each server is a `server.json`. Installing one writes a
/// server into the person's own profile and turns it off for every agent, so nothing starts until it is allowed here; what it
/// would write, and the digest of the `server.json` that was shown, are in front of the person before they say yes.
class McpsBody extends StatefulWidget {
  const McpsBody({super.key, required this.controller, required this.view});
  final LoadoutController controller;
  final StoreView view;

  @override
  State<McpsBody> createState() => _McpsBodyState();
}

class _McpsBodyState extends State<McpsBody> with AutomaticKeepAliveClientMixin {
  LoadoutController get c => widget.controller;
  StoreView get view => widget.view;
  bool get discover => view.discover;

  @override
  bool get wantKeepAlive => true;

  @override
  void dispose() {
    address.dispose();
    super.dispose();
  }

  Future<void> _removeServer(BuildContext context, String name) async {
    if (!await confirmRemoval(
      context,
      title: 'Remove $name?',
      action: context.t('common.remove'),
      body: 'Its entry is taken out of ${Brand.configFile}, with which agents may start it. The program and files it runs are not touched, and adding it again installs it once more.',
    )) {
      return;
    }
    if (!mounted) return;
    await c.removeMcp(name);
  }

  Future<void> _removeRegistry(BuildContext context, String address) async {
    if (!await confirmRemoval(
      context,
      title: 'Stop reading ${registryShown(address)}?',
      action: context.t('common.remove'),
      body: 'It is taken out of ${Brand.configFile}. The servers installed from it stay installed, and adding it again reads it once more.',
    )) {
      return;
    }
    if (!mounted) return;
    await c.removeRegistry(address);
  }

  @override
  Widget build(BuildContext context) {
    super.build(context);
    final problem = c.problem == null
        ? const <Widget>[]
        : [
            Padding(
              padding: const EdgeInsets.only(bottom: 8),
              child: Text(showHidden(c.problem!), key: const Key('mcps-problem'), style: TextStyle(color: Theme.of(context).colorScheme.error)),
            ),
          ];
    return discover ? _discover(context, problem) : _installed(context, problem);
  }

  Widget _installed(BuildContext context, List<Widget> head) {
    final servers = c.installedMcp();
    if (servers.isEmpty) {
      return CardList(header: [
        ...head,
        const Text('No MCP servers yet. An MCP server gives an agent tools; none starts until you allow it.', key: Key('mcps-none')),
        const SizedBox(height: 8),
        Align(
          alignment: Alignment.centerLeft,
          child: FilledButton.tonal(key: const Key('mcps-to-discover'), onPressed: () => view.discover = true, child: Text(context.t('store.to_available_mcps'))),
        ),
      ]);
    }
    final shown = [for (final server in servers) if (view.matches('${server.name}\n${_describe(server.server)}')) server];
    return CardList(
      header: [
        ...head,
        const Text('The servers your profile and your overlays define. One of yours starts only for an agent it is allowed for; an '
            'overlay\'s asks you when a session starts.'),
        const SizedBox(height: 8),
        if (shown.isEmpty) const Text('No installed server matches.', key: Key('mcps-installed-nothing')),
      ],
      evenFrom: compactCardWidth,
      cards: [for (final server in shown) _installedCard(context, server)],
    );
  }

  static String _describe(McpServer server) => switch (server) {
    McpStdio(:final command, :final args) => 'Starts $command${args.isEmpty ? '' : ' ${args.join(' ')}'}',
    McpHttp(:final url, :final sse) => 'Connects to $url${sse ? ' (SSE)' : ''}',
  };

  /// The server's card: its icon, name, a line about it and, for one you can allow, its switch. The rest is on the page the card opens.
  Widget _installedCard(BuildContext context, InstalledMcp server) {
    final allowed = server.fromOverlay ? 0 : c.allowedFor(server.name);
    final total = c.agents.length;
    return CompactCard(
      key: Key('mcp-installed-${server.name}'),
      leading: const LoadoutMark(name: 'mcp', icon: Icons.hub_outlined),
      title: server.name,
      summary: _describe(server.server),
      trailing: server.fromOverlay || total == 0
          ? null
          : Switch(
              key: Key('mcp-allowed-${server.name}'),
              value: allowed == total,
              onChanged: (value) => unawaited(c.setMcpAllowed(server.name, value)),
            ),
      onOpen: () => unawaited(showInstalledPage(
        context,
        title: server.name,
        listenable: c,
        present: () => c.installedMcp().any((each) => each.name == server.name),
        builder: (context) => _installedDetail(context, server),
      )),
    );
  }

  /// Everything about an installed server: what it starts, who may use it, where it came from and how to remove it.
  Widget _installedDetail(BuildContext context, InstalledMcp server) {
    final origin = server.origin;
    final allowed = server.fromOverlay ? 0 : c.allowedFor(server.name);
    final total = c.agents.length;
    final text = Theme.of(context).textTheme;
    return LoadoutCard(
      key: Key('mcp-detail-${server.name}'),
      leading: const LoadoutMark(name: 'mcp', icon: Icons.hub_outlined),
      title: server.name,
      lines: [
        _describe(server.server),
        if (server.fromOverlay) 'Off until you allow it, when a session asks' else if (total == 0) 'No agent to allow it for' else
          allowed == 0 ? 'Off for every agent' : 'Allowed for $allowed of $total agents',
      ],
      provenance: origin != null
          ? 'from the registry ${registryShown(origin.registry)} · ${origin.server} ${origin.version} · ${_short(origin.digest)}'
          : server.fromOverlay ? 'comes with the overlay ${server.layer.substring(8)}' : 'written in ${Brand.configFile} by hand',
      trailing: server.fromOverlay || total == 0
          ? null
          : Column(crossAxisAlignment: CrossAxisAlignment.end, children: [
              Switch(
                key: Key('mcp-detail-allowed-${server.name}'),
                value: allowed == total,
                onChanged: (value) => unawaited(c.setMcpAllowed(server.name, value)),
              ),
              Text(allowed == total ? 'Allowed' : 'Off', style: text.labelSmall),
            ]),
      footer: server.fromOverlay
          ? null
          : Align(
              alignment: Alignment.centerLeft,
              child: TextButton(
                key: Key('mcp-remove-${server.name}'),
                onPressed: c.busy != null ? null : () => unawaited(_removeServer(context, server.name)),
                child: const Text('Remove'),
              ),
            ),
    );
  }

  static String _short(String digest) => digest.length > 19 ? '${digest.substring(0, 19)}…' : digest;

  Widget _discover(BuildContext context, List<Widget> head) {
    final host = registryShown(c.selectedRegistry);
    return CardList(
      header: [
        ...head,
        _registryRow(context),
        Text('Listed by $host. A registry\'s listing is its publishers\' claim: what installing would write is shown from the server\'s '
            'own description, and nothing runs until you allow it. Search asks the registry when you press Enter.',
            style: Theme.of(context).textTheme.bodySmall),
        const SizedBox(height: 8),
        if (c.loadingRegistry) const LinearProgressIndicator(),
        if (c.registryProblem case final problem?)
          Text(showHidden(problem), key: const Key('mcps-registry-problem'), style: TextStyle(color: Theme.of(context).colorScheme.error)),
        if (c.registryRead && !c.loadingRegistry && c.registryProblem == null && c.registryEntries.isEmpty)
          const Text('The registry lists nothing for that.', key: Key('mcps-nothing')),
      ],
      cards: [for (final entry in c.registryEntries) _entryCard(context, entry, host)],
      footer: [
        if (c.registryNext != null && !c.loadingRegistry)
          Align(
            alignment: Alignment.centerLeft,
            child: TextButton(key: const Key('mcps-more'), onPressed: () => unawaited(c.loadRegistry(more: true)), child: const Text('Show more')),
          ),
      ],
    );
  }

  final address = TextEditingController();
  String? addressProblem;

  /// Which registry Discover lists, and a field to add one: an address that serves the registry's API, or a git source of a file in
  /// its list shape.
  Widget _registryRow(BuildContext context) {
    final added = c.config.storeRegistries;
    return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
      Wrap(spacing: 8, runSpacing: 4, crossAxisAlignment: WrapCrossAlignment.center, children: [
        for (final each in c.registries)
          ChoiceChip(
            key: Key('mcps-registry-${registryShown(each)}'),
            label: Text(registryShown(each)),
            selected: each == c.selectedRegistry,
            onSelected: c.loadingRegistry ? null : (_) => unawaited(c.selectRegistry(each)),
          ),
        if (added.contains(c.selectedRegistry) ||
            c.generatedRegistryOf(c.selectedRegistry) != null ||
            (!c.officialRegistryNamed && c.selectedRegistry == c.defaultRegistry && c.registries.contains(c.selectedRegistry)))
          TextButton(
            key: const Key('mcps-registry-remove'),
            onPressed: c.busy != null ? null : () => unawaited(_removeRegistry(context, c.selectedRegistry)),
            child: const Text('Remove this registry'),
          ),
      ]),
      const SizedBox(height: 8),
      Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Expanded(
          child: TextField(
            key: const Key('mcps-registry-address'),
            controller: address,
            decoration: InputDecoration(
              labelText: 'Add a registry',
              hintText: 'https://registry.example  or  <git repository>@main#servers.json',
              errorText: addressProblem,
            ),
            onSubmitted: (_) => unawaited(_addRegistry()),
          ),
        ),
        const SizedBox(width: 8),
        FilledButton.tonal(key: const Key('mcps-registry-add'), onPressed: () => unawaited(_addRegistry()), child: const Text('Add')),
      ]),
      const SizedBox(height: 12),
    ]);
  }

  Future<void> _addRegistry() async {
    final problem = await c.addRegistry(address.text);
    if (!mounted) return;
    setState(() {
      addressProblem = problem;
      if (problem == null) address.clear();
    });
  }

  Widget _entryCard(BuildContext context, McpRegistryEntry entry, String host) {
    final installed = c.installedMcp().any((server) => server.origin?.server == entry.name);
    final runtimes = {for (final option in optionsOf(entry.server)) ?option.runtime};
    return StoreCard(
      key: Key('mcp-entry-${entry.name}'),
      leading: const LoadoutMark(name: 'mcp', icon: Icons.hub_outlined),
      title: entry.title,
      summary: entry.description.isEmpty ? null : entry.description,
      source: 'from the registry $host · ${entry.name} ${entry.version}${entry.repositoryUrl == null ? '' : ' · ${entry.repositoryUrl}'}',
      compatibility: runtimes.isEmpty ? null : 'Needs ${(runtimes.toList()..sort()).join(' or ')}',
      state: installed ? 'Installed' : null,
      actionLabel: 'Install',
      actionKey: Key('mcp-install-${entry.name}'),
      onAction: () => unawaited(_review(entry)),
      onReview: () => unawaited(_review(entry, ask: true)),
      onOpen: () => unawaited(_details(entry, host, installed)),
    );
  }

  Future<void> _details(McpRegistryEntry entry, String host, bool installed) async {
    final runtimes = {for (final option in optionsOf(entry.server)) ?option.runtime};
    await Navigator.of(context).push<void>(selectablePage(
      builder: (_) => EntryDetails(
        key: Key('mcp-details-${entry.name}'),
        title: entry.title,
        leading: const LoadoutMark(name: 'mcp', icon: Icons.hub_outlined),
        from: 'the registry $host',
        summary: entry.description.isEmpty ? null : entry.description,
        state: installed ? 'Installed' : null,
        overview: {
          'Homepage': ?entry.websiteUrl,
          'Repository': ?entry.repositoryUrl,
        },
        source: {'Registry': host, 'Server': entry.name, 'Version': entry.version},
        requirements: [for (final runtime in runtimes.toList()..sort()) 'The runtime $runtime, which ${Brand.name} does not install'],
        technical: {'server.json digest': entry.digest},
        action: FilledButton.tonal(
          key: const Key('entry-details-action'),
          onPressed: () => unawaited(_review(entry, fromDetails: true, ask: true)),
          child: const Text('Review and install…'),
        ),
      ),
    ));
  }

  /// Installs the server at once when nothing is left for the person to choose: one way to run it that this computer can, no value
  /// it needs, and a name that is free. Otherwise, and with [ask], shows what installing would write, from the `server.json`
  /// fetched, and writes it only on a yes.
  Future<void> _review(McpRegistryEntry entry, {bool fromDetails = false, bool ask = false}) async {
    final options = optionsOf(entry.server);
    final found = <String, bool>{};
    for (final option in options) {
      final runtime = option.runtime;
      if (runtime != null && !found.containsKey(runtime)) found[runtime] = await c.findProgram?.call(runtime) != null;
    }
    if (!mounted) return;
    final usable = [for (final option in options) if (option.refusal == null && (option.runtime == null || found[option.runtime] == true)) option];
    final name = entry.installName;
    final (McpOption, String)? plain = !ask && usable.length == 1 && usable.single.needs.isEmpty && isEntryName(name) && !c.config.profile.mcp.containsKey(name)
        ? (usable.single, name)
        : null;
    final picked = plain ?? await showSelectableDialog<(McpOption, String)>(
      context: context,
      builder: (_) => McpInstallDialog(
        entry: entry,
        options: options,
        runtimeFound: found,
        registry: registryShown(c.selectedRegistry),
        taken: {...c.config.profile.mcp.keys},
        agents: c.agents,
      ),
    );
    if (picked == null) return;
    await c.run('Installing ${entry.title}', () async {
      await c.installMcp(entry, picked.$1, picked.$2);
    });
    if (!mounted) return;
    if (plain != null && c.problem == null) ShellNotices.maybeOf(context)?.show(context.t('store.mcp_installed_off', {'name': picked.$2}));
    if (fromDetails) Navigator.of(context).pop();
    view.discover = false;
  }
}

/// What installing one registry server would write, with each way to run it, what each needs of this computer, and why Canoa
/// refuses the ones it does.
class McpInstallDialog extends StatefulWidget {
  const McpInstallDialog({super.key, required this.entry, required this.options, required this.runtimeFound,
      required this.registry, required this.taken, required this.agents});

  final McpRegistryEntry entry;
  final List<McpOption> options;

  /// Whether each runtime a package needs is on this computer.
  final Map<String, bool> runtimeFound;
  final String registry;

  /// The names `[profile.mcp]` already holds.
  final Set<String> taken;
  final List<String> agents;

  @override
  State<McpInstallDialog> createState() => _McpInstallDialogState();
}

class _McpInstallDialogState extends State<McpInstallDialog> {
  late int chosen = widget.options.indexWhere(_installable).clamp(0, widget.options.isEmpty ? 0 : widget.options.length - 1);
  late final TextEditingController name = TextEditingController(text: widget.entry.installName);

  bool _installable(McpOption option) => option.refusal == null && (option.runtime == null || widget.runtimeFound[option.runtime] == true);

  String? _whyNot(McpOption option) {
    if (option.refusal case final why?) return 'Not installed by ${Brand.name}: $why';
    if (option.runtime case final runtime? when widget.runtimeFound[runtime] != true) {
      return 'Needs $runtime, which is not on this computer. ${Brand.name} installs no runtime.';
    }
    return null;
  }

  @override
  void dispose() {
    name.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    final entry = widget.entry;
    final nameProblem = !isEntryName(name.text)
        ? 'A name has 1 to 64 letters, digits, - or _'
        : widget.taken.contains(name.text) ? '${Brand.configFile} already has a server named ${name.text}' : null;
    final option = widget.options.isEmpty ? null : widget.options[chosen];
    return AlertDialog(
      key: const Key('mcp-install-dialog'),
      title: Text('Install ${oneLine(entry.title)}?'),
      content: SizedBox(
        width: 560,
        child: SingleChildScrollView(
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
            Text('What the registry ${widget.registry} says', style: text.titleSmall),
            Text(oneLine('${entry.name} ${entry.version}'), key: const Key('mcp-claims')),
            if (entry.description.isNotEmpty) Text(oneLine(entry.description)),
            if (entry.repositoryUrl != null) Text(oneLine('Repository ${entry.repositoryUrl}')),
            if (entry.websiteUrl != null) Text(oneLine('Website ${entry.websiteUrl}')),
            Text('server.json digest ${entry.digest}', key: const Key('mcp-digest'), style: text.bodySmall),
            const Divider(height: 24),
            if (widget.options.isEmpty)
              const Text('It lists no package and no remote address, so there is nothing to install.', key: Key('mcp-no-options')),
            RadioGroup<int>(
              groupValue: chosen,
              onChanged: (value) => setState(() => chosen = value ?? chosen),
              child: Column(children: [
                for (final (index, each) in widget.options.indexed)
                  RadioListTile<int>(
                    key: Key('mcp-option-$index'),
                    dense: true,
                    enabled: _installable(each),
                    contentPadding: EdgeInsets.zero,
                    value: index,
                    title: Text(oneLine(each.label)),
                    subtitle: Text(oneLine([
                      if (each.commandLine != null) (each.kind == 'remote' ? 'Connects to ${each.commandLine}' : 'Starts ${each.commandLine}'),
                      ?_whyNot(each),
                    ].join('\n')), key: Key('mcp-option-text-$index')),
                  ),
              ]),
            ),
            if (option != null && option.refusal == null) ...[
              for (final need in option.needs) Text(oneLine(need.describe()), key: Key('mcp-need-${need.name}')),
              const SizedBox(height: 8),
              TextField(
                key: const Key('mcp-name'),
                controller: name,
                onChanged: (_) => setState(() {}),
                decoration: InputDecoration(labelText: 'Name in ${Brand.configFile}', errorText: nameProblem),
              ),
            ],
            const SizedBox(height: 8),
            Text(widget.agents.isEmpty
                ? 'It is written to your profile, and off until you allow it in the Store.'
                : 'It is written to your profile and turned off for ${widget.agents.join(', ')}: nothing starts until you allow it in the Store.',
                key: const Key('mcp-off-note')),
          ]),
        ),
      ),
      actions: [
        TextButton(onPressed: () => Navigator.pop(context), child: const Text('Cancel')),
        FilledButton(
          key: const Key('mcp-install-confirm'),
          onPressed: option == null || !_installable(option) || nameProblem != null ? null : () => Navigator.pop(context, (option, name.text)),
          child: const Text('Install, off until allowed'),
        ),
      ],
    );
  }
}
