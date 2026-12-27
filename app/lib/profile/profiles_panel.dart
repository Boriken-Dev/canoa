import 'dart:async';
import 'dart:convert';

import 'package:coqui_aos/coqui_aos.dart' as aos;
import 'package:material_ui/material_ui.dart';

import '../brand.dart';
import '../config/canoa_config.dart';
import '../l10n/app_text.dart';
import '../store/prepare_lines.dart';
import '../store/skills.dart';
import '../store/store_icon.dart';
import '../store/store.dart' show installedManifests;
import '../store/overlay_page.dart';
import 'aos_support.dart';
import 'overlay_layer.dart';
import 'overlays.dart';
import 'profile.dart';
import 'profile_editor.dart';
import 'profile_home.dart';
import 'profile_layers.dart';
import 'project_trust.dart';
import '../selectable.dart';
import '../settings/setting_layers.dart' show SettingNote;
import '../settings/settings_row.dart' show ScopeBar;

/// The effective profile of each agent, every value beside the layer it came from; the overlays, which install and sync
/// only on a click that shows what changes; and the trusted project directories, each revocable.
class ProfilesPanel extends StatefulWidget {
  const ProfilesPanel({super.key, required this.config, required this.agents, this.home, this.workingDirectory,
      this.onPin, this.onLoadout, this.onChange, this.choicesFor});

  /// What the agent of a source offers before a session starts, which a profile's editor offers beside its model, effort and mode.
  final Future<ProfileChoices?> Function(String source)? choicesFor;

  final CanoaConfig config;

  /// The agents to choose among, by label.
  final List<String> agents;

  /// This computer's overlays and trust; none in a web build.
  final ProfileHome? home;

  /// The directory whose project profile is shown first, if any.
  final String? workingDirectory;

  /// Pins the overlay [name] in canoa.cfg to the tree digest just installed, and gives the configuration saved.
  final Future<CanoaConfig?> Function(String name, String digest)? onPin;

  /// Opens the Store, where overlays are found, installed and chosen; without it there is nowhere to.
  final VoidCallback? onLoadout;

  /// Applies and writes an edit of canoa.cfg; without it the profiles are listed and not edited.
  final Future<void> Function(CanoaConfig Function(CanoaConfig))? onChange;

  @override
  State<ProfilesPanel> createState() => ProfilesPanelState();
}

class ProfilesPanelState extends State<ProfilesPanel> {
  late String agent = widget.agents.isEmpty ? '' : widget.agents.first;
  late CanoaConfig config = widget.config;
  late final directory = TextEditingController(text: widget.workingDirectory ?? '');
  ProfileLayers? layers;
  String? busy, problem;

  /// The profile being edited: its name in canoa.cfg (null for a new one) and what the editor starts from.
  ({String? original, Preset preset})? _editing;

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void didUpdateWidget(ProfilesPanel oldWidget) {
    super.didUpdateWidget(oldWidget);
    // Settings holds the configuration the person is editing, which this panel shows once it is told.
    if (!identical(oldWidget.config, widget.config)) config = widget.config;
  }

  /// Writes the profile [name] (in place of [original], which a rename takes out) as [preset]; the refusal when it cannot be.
  Future<String?> _savePreset(String? original, String name, Preset preset) async {
    final all = <String, Preset>{};
    var placed = false;
    for (final MapEntry(:key, :value) in config.presets.entries) {
      if (key == original) {
        all[name] = preset;
        placed = true;
      } else {
        all[key] = value;
      }
    }
    if (!placed) all[name] = preset;
    return _change((held) => held.withPresets(all));
  }

  Future<String?> _change(CanoaConfig Function(CanoaConfig) edit) async {
    final change = widget.onChange;
    if (change == null) return '${Brand.configFile} is not written from here';
    try {
      final next = edit(config);
      await change((held) => edit(held));
      if (mounted) setState(() => config = next);
      return null;
    } on FormatException catch (error) {
      return error.message;
    } on Object catch (error) {
      return '${Brand.configFile} could not be written: $error';
    }
  }

  Future<void> _deletePreset(String name) async {
    final sure = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text('Delete $name?'),
        content: const Text('New sessions stop offering it. Sessions already running keep what they started with.'),
        actions: [
          TextButton(onPressed: () => Navigator.pop(context, false), child: const Text('Keep it')),
          FilledButton(key: const Key('profile-delete-confirm'), onPressed: () => Navigator.pop(context, true), child: const Text('Delete')),
        ],
      ),
    );
    if (sure != true || !mounted) return;
    final refused = await _change((held) => held.withPresets({...held.presets}..remove(name)));
    if (mounted) setState(() => problem = refused);
  }

  String _presetSummary(Preset preset) => [
    ?preset.source,
    if (preset.model != null || preset.effort != null) [?preset.model, ?preset.effort].join(' / '),
    if (preset.mode case final mode?) 'mode $mode',
    if (!preset.access.isEmpty)
      'access ${[?preset.access.sandbox, if (preset.access.network case final net?) net ? 'network' : 'no network', ?preset.access.approvals].join(' ')}',
    if (preset.context != null) 'starting instructions',
    if (preset.loadout case final loadout?) 'loadout $loadout',
  ].join(' · ');

  Widget _presets(BuildContext context) {
    final editing = _editing;
    final presets = config.presets;
    return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
      Row(children: [
        Expanded(child: Text('Profiles', style: Theme.of(context).textTheme.titleMedium)),
        if (widget.onChange != null && editing == null)
          TextButton(
            key: const Key('profile-new'),
            onPressed: () => setState(() => _editing = (original: null, preset: const Preset())),
            child: const Text('New profile'),
          ),
      ]),
      const Text('A profile holds the values a new session starts with, chosen by name at its footer: its source, model, effort, '
          'mode and starting instructions. The default profile is always there: a session that names no other starts with it, '
          'and what you set in it is what every new session gets. Your own profile (the user layer below) is what every session gets, '
          'whatever profile it is given; a profile sits above it. The account and the permissions are never part of a profile.'),
      for (final MapEntry(key: name, value: preset) in presets.entries)
        ListTile(
          key: Key('profile-row-$name'),
          dense: true,
          title: Text(name == presetDefault ? 'Default' : name),
          subtitle: Text(visible(_presetSummary(preset).isEmpty ? 'Sets nothing' : _presetSummary(preset))),
          trailing: widget.onChange == null
              ? null
              : Row(mainAxisSize: MainAxisSize.min, children: [
                  TextButton(
                    key: Key('profile-edit-$name'),
                    onPressed: editing != null ? null : () => setState(() => _editing = (original: name, preset: preset)),
                    child: const Text('Edit'),
                  ),
                  TextButton(
                    key: Key('profile-copy-$name'),
                    onPressed: editing != null ? null : () => setState(() => _editing = (original: null, preset: preset)),
                    child: const Text('Copy'),
                  ),
                  // The default profile is always there: it can be edited and copied, never removed.
                  if (name != presetDefault)
                    TextButton(
                      key: Key('profile-delete-$name'),
                      onPressed: editing != null ? null : () => unawaited(_deletePreset(name)),
                      child: const Text('Delete'),
                    ),
                ]),
        ),
      if (editing != null)
        ProfileEditor(
          key: ValueKey('profile-editor-${editing.original}-${editing.preset.hashCode}'),
          original: editing.original,
          preset: editing.preset,
          taken: presets.keys.toSet(),
          sources: widget.agents,
          loadouts: config.loadouts.keys.toList(),
          choicesFor: widget.choicesFor,
          onSave: (name, preset) async {
            final refused = await _savePreset(editing.original, name, preset);
            if (refused == null && mounted) setState(() => _editing = null);
            return refused;
          },
          onCancel: () => setState(() => _editing = null),
        ),
    ]);
  }

  @override
  void dispose() {
    directory.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    final dir = directory.text.trim();
    final found = await profileLayers(
      overlays: config.overlays,
      user: config.profileWithChosenSkills,
      agents: config.agentProfiles,
      agent: agent,
      home: widget.home,
      workingDirectory: dir.isEmpty ? null : dir,
      iconLimits: config.store.iconLimits,
      skillPins: config.skillPins,
    );
    await widget.home?.trust.load();
    if (mounted) setState(() => layers = found);
  }

  Future<void> _run(String what, Future<void> Function() action) async {
    setState(() {
      busy = what;
      problem = null;
    });
    try {
      await action();
    } on Object catch (error) {
      if (mounted) setState(() => problem = '$what: $error');
    } finally {
      if (mounted) setState(() => busy = null);
    }
    await _load();
  }

  Future<void> _sync(String name, GitOverlay source) => _run('Checking $name', () async {
    final home = widget.home!;
    final update = await home.overlays.check(name, source);
    final skills = await _reviewSkills(home, name, update);
    if (!mounted) return;
    final prepares = await _prepareLines(home, update);
    if (!mounted) return;
    final apply = await showSelectableDialog<bool>(
        context: context, builder: (_) => OverlayUpdateDialog(update: update, skills: skills, prepares: prepares));
    if (apply != true) return;
    final record = await home.overlays.apply(update);
    if (skills != null && !skills.isEmpty) await installSkills(home.overlays, skills);
    final pinned = await widget.onPin?.call(name, record.digest!);
    if (pinned != null && mounted) setState(() => config = pinned);
    // What the dialog listed runs on the same yes, once the files are in place and pinned.
    if (prepares.isNotEmpty) await home.overlays.prepare(name);
  });

  /// What applying [update] also runs, from the manifest just fetched: none when it cannot be read.
  Future<List<String>> _prepareLines(ProfileHome home, OverlayUpdate update) async {
    try {
      final files = await home.overlays.read(update);
      final read = treeOfFiles(files);
      return prepareLines(aos.readOverlay(read.tree, aos.defaultSettings).manifest, files, home.os);
    } on aos.AosError {
      return const [];
    }
  }

  /// What syncing [name] would do with the skills it names from elsewhere, from the manifest just fetched. No catalog is
  /// read here, so a name resolved through one before stays as it was resolved and a new one is reported unresolved.
  Future<SkillReview?> _reviewSkills(ProfileHome home, String name, OverlayUpdate update) async {
    try {
      final read = treeOfFiles(await home.overlays.read(update));
      final manifest = aos.readOverlay(read.tree, aos.defaultSettings).manifest;
      return await reviewSkills(home.overlays, identity: name, manifest: manifest, tree: read.tree,
          others: await installedManifests(home, config, except: name), pins: config.skillPins);
    } on aos.AosError {
      return null;
    }
  }

  Future<void> _trust(ProjectLayer project) async {
    final bytes = project.profile;
    if (bytes == null) return;
    final yes = await showSelectableDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text('Trust this directory?'),
        content: SizedBox(width: 520, child: SingleChildScrollView(child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
          children: [
            Text('${project.directory}\n\nIts $projectProfileFile, which agents started there will use as it is now. '
                'If it changes, it is ignored until you trust it again.'),
            const SizedBox(height: 12),
            SelectableText(visible(utf8.decode(bytes, allowMalformed: true)),
                style: const TextStyle(fontFamily: 'monospace')),
          ],
        ))),
        actions: [
          TextButton(onPressed: () => Navigator.pop(context, false), child: const Text('Cancel')),
          FilledButton(onPressed: () => Navigator.pop(context, true), child: const Text('Trust')),
        ],
      ),
    );
    if (yes == true) await _run('Trusting', () => widget.home!.trust.trust(project.directory, bytes));
  }

  @override
  Widget build(BuildContext context) {
    final home = widget.home;
    final found = layers;
    final project = found?.project;
    return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: [
          const Text('What an agent starts with, layer by layer: built-in, overlays, yours, the project\'s once you '
              'trust it, the agent\'s entry, then the session. A later layer wins.'),
          ScopeBar(
            fieldKey: const Key('profile-agent'),
            label: 'agent',
            value: widget.agents.contains(agent) ? agent : null,
            choices: widget.agents,
            onChanged: (value) {
              setState(() => agent = value);
              _load();
            },
          ),
          if (home != null)
            TextField(
              key: const Key('profile-directory'),
              controller: directory,
              decoration: const InputDecoration(labelText: 'Working directory, for its project profile'),
              onSubmitted: (_) => _load(),
            ),
          if (project != null) _projectRow(project),
          const SizedBox(height: 12),
          _presets(context),
          const SizedBox(height: 12),
          Text('Effective profile', style: Theme.of(context).textTheme.titleMedium),
          if (found == null) const LinearProgressIndicator() else EffectiveTable(effective: found.effective),
          for (final note in found?.notes ?? const <LayerNote>[])
            Text(visible('${note.layer}: ${note.text}'), style: Theme.of(context).textTheme.bodySmall),
          const SizedBox(height: 12),
          Row(children: [
            Expanded(child: Text('Overlays', style: Theme.of(context).textTheme.titleMedium)),
            if (widget.onLoadout case final open?)
              TextButton(
                key: const Key('profile-store'),
                onPressed: busy != null ? null : open,
                child: const Text('Store…'),
              ),
          ]),
          if (config.overlays.isEmpty) const Text('None yet: find some in the Store.'),
          for (final MapEntry(key: name, value: source) in config.overlays.entries) _overlayRow(name, source),
          for (final report in found?.effective.overlays ?? const <OverlayReport>[]) OverlayReportView(report: report),
          if (home != null && home.trust.projects.isNotEmpty) ...[
            const SizedBox(height: 12),
            Text('Trusted directories', style: Theme.of(context).textTheme.titleMedium),
            for (final trusted in home.trust.projects)
              ListTile(
                dense: true,
                title: Text(trusted.directory),
                trailing: TextButton(
                  key: Key('profile-revoke-${trusted.directory}'),
                  onPressed: busy != null ? null : () => _run('Revoking', () => home.trust.revoke(trusted.directory)),
                  child: const Text('Stop trusting'),
                ),
              ),
          ],
          if (busy != null) Text('$busy…'),
          if (problem != null) Text(visible(problem!), style: TextStyle(color: Theme.of(context).colorScheme.error)),
        ],
    );
  }

  AosLayer? _aos(String name) => layers?.layers.where((layer) => layer.aos?.identity == name).firstOrNull?.aos;

  /// The overlay's `[about]` summary, shown as plain text and never given to an agent.
  String? _summary(String name) => _aos(name)?.about['summary'];

  Widget? _icon(String name) {
    final aos = _aos(name);
    final path = aos?.about['icon'];
    final bytes = path == null ? null : aos?.icon[path];
    return path == null || bytes == null
        ? null
        : OverlayIcon(name: name, path: path, bytes: bytes, limits: config.store.iconLimits);
  }

  Widget _projectRow(ProjectLayer project) {
    final (text, action) = switch (project.state) {
      TrustState.none => ('This directory has no $projectProfileFile', null),
      TrustState.untrusted => ('Its $projectProfileFile is ignored: you have not trusted this directory', 'Trust'),
      TrustState.changed => ('Its $projectProfileFile changed since you trusted it, so it is ignored', 'Trust again'),
      TrustState.trusted => ('Its $projectProfileFile is used', null),
    };
    return ListTile(
      dense: true,
      title: Text(text),
      trailing: action == null
          ? null
          : TextButton(key: const Key('profile-trust'), onPressed: busy != null ? null : () => _trust(project),
              child: Text(action)),
    );
  }

  /// [subtitle] under the words that say which layer of canoa.cfg gives the overlay [name], when a lower one does.
  Widget _noted(String name, Widget subtitle) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [SettingNote(configKey: ['overlays', name]), subtitle],
  );

  Widget _overlayRow(String name, OverlaySource source) {
    final home = widget.home;
    switch (source) {
      case DirOverlay(:final dir, :final pin):
        final any = config.anyHooksOf(name);
        return ListTile(dense: true, leading: _icon(name), title: Text(name), subtitle: _noted(name, Text(visible([
          ?_summary(name),
          'The directory $dir, read in place, ${pin == null ? 'not pinned' : 'pinned to $pin'}',
          // A pin holds the folder to one version, so `true` adds nothing to it.
          if (any.isNotEmpty && pin == null) context.t('hooks.any', {'file': Brand.configFile, 'where': any.join(', ')}),
        ].join('\n')))));
      case GitOverlay():
        final installed = home?.overlays.installed(name);
        final state = home == null
            ? 'Installed by the desktop app'
            : installed == null
            ? 'Not installed'
            : installed.source != source.spec
            ? 'Installed from ${installed.source}: sync to use ${source.spec}'
            : 'At ${installed.commit}, ${source.pin == null ? 'not pinned' : 'pinned to ${source.pin}'}';
        return ListTile(
          dense: true,
          leading: _icon(name),
          title: Text('$name  ${source.spec}'),
          subtitle: _noted(name, Text(visible([?_summary(name), state].join('\n')))),
          trailing: home == null
              ? null
              : TextButton(
                  key: Key('profile-sync-$name'),
                  onPressed: busy != null ? null : () => _sync(name, source),
                  child: Text(installed == null ? 'Install…' : 'Check for changes…'),
                ),
        );
    }
  }
}

/// [text] with every control, format or bidirectional character but a line break or tab shown as `<U+XXXX>`, so what
/// a person reads is what the file says.
String visible(String text) => text.replaceAllMapped(
  RegExp('[\u0000-\u0008\u000b-\u001f\u007f-\u009f\u00ad\u200b-\u200f\u202a-\u202e\u2060-\u206f\ufeff]'),
  (match) => '<U+${match[0]!.codeUnitAt(0).toRadixString(16).toUpperCase().padLeft(4, '0')}>',
);

/// What installing or syncing an overlay changes, shown before anything is: the commits and every file.
class OverlayUpdateDialog extends StatelessWidget {
  const OverlayUpdateDialog({super.key, required this.update, this.skills, this.prepares = const []});
  final OverlayUpdate update;

  /// What applying also runs, outside any agent: the dependencies installed and the setup, one line each.
  final List<String> prepares;

  /// What applying does with the skills the overlay names from elsewhere; the one yes covers them.
  final SkillReview? skills;

  @override
  Widget build(BuildContext context) {
    Widget files(String label, List<String> paths) => paths.isEmpty
        ? const SizedBox.shrink()
        : Text('$label (${paths.length}):\n${paths.map((path) => '  $path').join('\n')}');
    return AlertDialog(
      title: Text(update.from == null ? 'Install ${update.name}?' : 'Sync ${update.name}?'),
      content: SizedBox(width: 520, child: SingleChildScrollView(child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: [
          Text('${update.source.spec}\n${update.from == null ? '' : 'From ${update.from}\n'}To ${update.commit}\n'
              'Tree digest ${update.digest}: applying pins it in ${Brand.configFile}, and ${Brand.name} checks it each time the overlay is used.'),
          if (update.changesNothing) const Text('Nothing changes.'),
          files('Added', update.added),
          files('Changed', update.changed),
          files('Removed', update.removed),
          files('Left out: no part of an overlay (.git, node_modules, ...), never installed', update.skipped),
          if (skills case final review? when !review.isEmpty) ...[
            const SizedBox(height: 8),
            Text('Skills from elsewhere', key: const Key('overlay-skills')),
            Text(review.fetches
                ? 'Applying fetches these, each from its source and checked against its pin, with the overlay as one yes. '
                    'Fetching runs nothing.'
                : 'Applying fetches none of these.'),
            SkillRows(items: review.items),
          ],
          if (update.manifest case final manifest?) ...[
            const Text('Its OVERLAY.md or overlay.cfg, which reaches agents once applied:'),
            SelectableText(visible(manifest), style: const TextStyle(fontFamily: 'monospace')),
          ] else
            const Text('It has no OVERLAY.md or overlay.cfg: its conventional files (skills, CONTEXT.md, env, rules) apply.'),
          if (prepares.isNotEmpty) ...[
            const SizedBox(height: 8),
            const Text('Applying also runs, outside any agent, on this computer:', key: Key('overlay-prepares')),
            for (final line in prepares) Text(visible(line)),
          ],
          const Text('Nothing else from it runs now. What it sets reaches agents started after this; Settings, Profiles shows '
              'what ${Brand.name} does not apply.'),
        ],
      ))),
      actions: [
        TextButton(onPressed: () => Navigator.pop(context, false), child: const Text('Cancel')),
        FilledButton(
          key: const Key('overlay-apply'),
          onPressed: update.changesNothing ? null : () => Navigator.pop(context, true),
          child: Text(update.from == null ? 'Install' : 'Apply'),
        ),
      ],
    );
  }
}

/// The effective profile as rows: what, its value (a reference as written, never resolved), and its layer.
class EffectiveTable extends StatelessWidget {
  const EffectiveTable({super.key, required this.effective});
  final EffectiveProfile effective;

  /// Each of [values] with where it comes from: `NAME from $VAR`, `NAME from the file P`, `NAME = text`.
  static String _reads(String what, Map<String, EnvValue> values) => values.isEmpty
      ? ''
      : '; $what ${[
          for (final MapEntry(:key, :value) in values.entries)
            switch (value) {
              EnvFromEnv(:final name) => '$key from \$$name',
              EnvFromFile(:final path) => '$key from the file $path',
              EnvLiteral(:final value) => '$key = $value',
              EnvReference(:final reference) => '$key from $reference',
              _ => '$key = ${describe(value)}',
            },
        ].join(', ')}';

  static String describe(Object? value) => switch (value) {
    EnvLiteral(:final value) => value,
    EnvFromEnv(:final name) => 'from the environment variable $name',
    EnvFromFile(:final path) => 'from the file $path',
    EnvText(:final text) => text,
    EnvPath(:final path) => "the overlay's $path",
    EnvReference(:final reference, :final optional) => 'from $reference${optional ? ', if granted' : ''}',
    EnvPaths(:final paths) =>
      [for (final (path, append) in paths) "${append ? 'appends' : 'prepends'} the overlay's $path"].join(', '),
    ProfileContext(:final text?) => text.length > 80 ? '${text.substring(0, 80)}…' : text,
    ProfileContext(:final file?) => 'the file $file',
    Skill(:final path) => path,
    McpStdio(:final command, :final args, :final env) =>
      'runs $command${args.isEmpty ? '' : ' ${args.join(' ')}'}${_reads('environment', env)}',
    McpHttp(:final url, :final sse, :final headers) => '${sse ? 'SSE' : 'HTTP'} $url${_reads('headers', headers)}',
    _ => '$value',
  };

  @override
  Widget build(BuildContext context) {
    final rows = <(String, String, String)>[
      if (effective.model case final value?) ('model', value.value, '${value.layer}'),
      if (effective.effort case final value?) ('effort', value.value, '${value.layer}'),
      if (effective.mode case final value?) ('mode', value.value, '${value.layer}'),
      if (effective.accessSandbox case final value?) ('access.sandbox', value.value, '${value.layer}'),
      if (effective.accessNetwork case final value?) ('access.network', '${value.value}', '${value.layer}'),
      if (effective.accessApprovals case final value?) ('access.approvals', value.value, '${value.layer}'),
      if (effective.context case final value?) ('context', describe(value.value), '${value.layer}'),
      if (effective.delegateDefault case final value?) ('delegate.default', value.value, '${value.layer}'),
      if (effective.delegateSources case final value?)
        ('delegate.sources', value.value.isEmpty ? 'none' : value.value.join(', '), '${value.layer}'),
      if (effective.delegateMaxRunning case final value?) ('delegate.max_running', '${value.value}', '${value.layer}'),
      for (final value in effective.contexts) ('context', describe(value.value), '${value.layer}'),
      for (final MapEntry(:key, :value) in effective.env.entries) ('env.$key', describe(value.value), '${value.layer}'),
      for (final MapEntry(:key, :value) in effective.skills.entries)
        ('skills.$key', describe(value.value), '${value.layer}'),
      for (final MapEntry(:key, :value) in effective.mcp.entries) ('mcp.$key', describe(value.value), '${value.layer}'),
      for (final removed in effective.removed) (removed.key, 'removed, was ${removed.was}', '${removed.layer}'),
    ];
    if (rows.isEmpty) return const Text('Nothing is set: the agent starts with its own defaults.');
    return Table(
      columnWidths: const {0: IntrinsicColumnWidth(), 1: FlexColumnWidth(), 2: IntrinsicColumnWidth()},
      children: [
        for (final (key, value, layer) in rows)
          TableRow(key: ValueKey('profile-row-$key'), children: [
            Padding(padding: const EdgeInsets.all(4), child: Text(key)),
            Padding(padding: const EdgeInsets.all(4), child: Text(visible(value))),
            Padding(padding: const EdgeInsets.all(4), child: Text(layer, key: Key('profile-layer-$key'))),
          ]),
      ],
    );
  }
}

/// An AOS overlay's report: its digest, what Canoa does not apply yet, and its non-default settings.
class OverlayReportView extends StatelessWidget {
  const OverlayReportView({super.key, required this.report});
  final OverlayReport report;

  @override
  Widget build(BuildContext context) {
    final lines = [
      '${report.layer}: digest ${report.digest}',
      for (final item in report.notApplied) '  $item: not applied by ${Brand.name} yet',
      for (final nonDefault in report.nonDefaults)
        '  non-default ${nonDefault.id}${nonDefault.subject.isEmpty ? '' : ': ${nonDefault.subject}'}',
    ];
    return Padding(
      padding: const EdgeInsets.only(top: 4),
      child: Text(visible(lines.join('\n')), key: Key('overlay-report-${report.layer.name}'),
          style: Theme.of(context).textTheme.bodySmall),
    );
  }
}

/// An overlay's `[about]` icon, from the bytes its tree digest covered, shown as [StillIcon] shows one: within [limits],
/// the still pixels of its first frame, or a placeholder drawn from its name.
class OverlayIcon extends StatelessWidget {
  const OverlayIcon({super.key, required this.name, required this.path, required this.bytes,
      this.limits});
  final String name;
  final String path;
  final List<int> bytes;
  final aos.Settings? limits;

  @override
  Widget build(BuildContext context) => StillIcon(name: name, path: path, bytes: bytes, size: 32, limits: limits);
}