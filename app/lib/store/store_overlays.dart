import 'dart:async';

import 'package:material_ui/material_ui.dart';

import 'package:caney/shell.dart' show ShellNotices;

import '../brand.dart';
import '../config/canoa_config.dart';
import '../l10n/app_text.dart';
import '../loadout/loadout_controller.dart';
import '../loadout/overlay_knowledge.dart';
import '../loadout/overlay_options.dart';
import '../profile/overlays.dart' show OverlayException;
import '../profile/profile.dart';
import '../profile/profiles_panel.dart' show OverlayIcon, OverlayUpdateDialog, visible;
import '../selectable.dart';
import 'overlay_needs.dart' show NeedLine;
import 'overlay_page.dart' show AllowOverlayExtension, OverlayPage, oneLine;
import 'programs.dart' show ProgramStores;
import 'programs_view.dart' show installRuntime;
import 'split_action.dart';
import 'store.dart';
import 'store_banner.dart';
import 'store_cards.dart';
import 'store_catalogs.dart';
import 'store_icon.dart';
import 'store_runtimes.dart' show programsTypeId;
import 'store_update_all.dart';
import 'update_badge.dart';
import 'store_view.dart';

/// The Overlays type: the overlays canoa.cfg names, and the overlays the catalogs list.
class OverlaysBody extends StatefulWidget {
  const OverlaysBody({super.key, required this.controller, required this.view, this.showType, this.runtimes, this.onAllowExtension});

  final LoadoutController controller;
  final StoreView view;
  final AllowOverlayExtension? onAllowExtension;

  /// Shows another type of the Store by its id, for an overlay that needs a runtime when there are no [runtimes] to install it from.
  final void Function(String id)? showType;

  /// The runtimes the host's Store installs, for a program an overlay needs and this computer lacks; none where the host does not
  /// grant installing programs.
  final ProgramStores? runtimes;

  @override
  State<OverlaysBody> createState() => _OverlaysBodyState();
}

class _OverlaysBodyState extends State<OverlaysBody> with AutomaticKeepAliveClientMixin {
  LoadoutController get c => widget.controller;
  StoreView get view => widget.view;

  @override
  bool get wantKeepAlive => true;

  @override
  Widget build(BuildContext context) {
    super.build(context);
    final problem = c.problem == null
        ? const <Widget>[]
        : [
            Padding(
              padding: const EdgeInsets.only(bottom: 8),
              child: Text(visible(c.problem!), key: const Key('loadout-problem'),
                  style: TextStyle(color: Theme.of(context).colorScheme.error)),
            ),
          ];
    return view.discover ? _discover(context, problem) : _installed(context, problem);
  }

  // Installed.

  Widget _installed(BuildContext context, List<Widget> head) {
    if (c.config.overlays.isEmpty) {
      return CardList(header: [
        ...head,
        Text(context.t('store.overlays_none'), key: const Key('overlays-none')),
        const SizedBox(height: 8),
        Align(
          alignment: Alignment.centerLeft,
          child: FilledButton.tonal(
            key: const Key('overlays-to-discover'),
            onPressed: () => view.discover = true,
            child: Text(context.t('store.to_available_overlays')),
          ),
        ),
      ]);
    }
    final shown = [
      for (final MapEntry(key: name, value: source) in c.config.overlays.entries)
        if (view.matches('$name\n${c.layerOf(name)?.aos?.about['summary'] ?? ''}') &&
            (view.catalogs.isEmpty || view.catalogs.contains(c.home?.overlays.installed(name)?.catalog)))
          (name, source),
    ];
    return CardList(
      header: [
        ...head,
        const Text('Each overlay a new session starts with, unless you turn it off here. A session already started keeps what it started with.'),
        const SizedBox(height: 8),
        if (c.home != null && c.config.overlays.values.any((source) => source is GitOverlay)) _updatesBar(context),
        if (shown.isEmpty) const Text('No installed overlay matches.', key: Key('overlays-installed-nothing')),
      ],
      evenFrom: compactCardWidth,
      cards: [for (final (name, source) in shown) _installedCard(context, name, source)],
    );
  }

  /// How many installed overlays hold an update, and the button that asks every source now.
  Widget _updatesBar(BuildContext context) {
    final count = c.updatable.length;
    final settled = c.availability.isNotEmpty && !c.availability.values.any((each) => each.checking);
    final summary = count > 0
        ? (count == 1 ? context.t('overlays.updates_one') : context.t('overlays.updates_many', {'count': count}))
        : settled
            ? context.t('overlays.updates_none')
            : '';
    return Padding(
      padding: const EdgeInsets.only(bottom: 8),
      child: Row(children: [
        Expanded(child: Text(summary, key: const Key('overlays-updates-summary'))),
        TextButton.icon(
          key: const Key('overlays-check-updates'),
          onPressed: c.busy != null ? null : () => unawaited(c.checkForUpdates(context.t('overlays.checking_sources'))),
          icon: const Icon(Icons.refresh, size: 18),
          label: Text(context.t('overlays.check_all_updates')),
        ),
      ]),
    );
  }

  /// The overlay's card: its icon, name, a line about it and its switch. The rest is on the page the card opens.
  Widget _installedCard(BuildContext context, String name, OverlaySource source) {
    final layer = c.layerOf(name);
    final aosLayer = layer?.aos;
    final icon = aosLayer?.about['icon'];
    final iconBytes = icon == null ? null : aosLayer?.icon[icon];
    final on = c.isDefaultOn(name);
    return CompactCard(
      key: Key('overlay-installed-$name'),
      leading: icon != null && iconBytes != null
          ? OverlayIcon(name: name, path: icon, bytes: iconBytes, limits: c.config.store.iconLimits)
          : OverlayPlaceholder(name: name, size: 32),
      title: name,
      summary: aosLayer?.about['summary'],
      trailing: Switch(
        key: Key('overlay-default-$name'),
        value: on,
        onChanged: (value) => unawaited(c.setDefault(name, value)),
      ),
      onOpen: () => unawaited(showInstalledPage(
          context,
          title: name,
          listenable: c,
          present: () => c.config.overlays.containsKey(name),
          builder: (context) {
            final now = c.config.overlays[name];
            return now == null ? const SizedBox.shrink() : _installedDetail(context, name, now);
          },
      )),
    );
  }

  /// Everything about an installed overlay: what it applies, where it came from, its options and what can be done with it.
  Widget _installedDetail(BuildContext context, String name, OverlaySource source) {
    final record = c.home?.overlays.installed(name);
    final found = c.availability[name];
    final hasUpdate = (found?.available ?? false) && source is GitOverlay;
    final layer = c.layerOf(name);
    final aosLayer = layer?.aos;
    final report = c.reportOf(name);
    final icon = aosLayer?.about['icon'];
    final iconBytes = icon == null ? null : aosLayer?.icon[icon];
    final provenance = switch (source) {
      DirOverlay(:final dir, :final pin) =>
        'the directory $dir, read in place · ${pin == null ? 'not pinned' : 'pinned ${_short(pin)}'}',
      GitOverlay() => [
        if (record?.catalog case final catalog?) 'from the catalog $catalog' else 'named in ${Brand.configFile} by hand',
        source.spec,
        if (record != null) 'commit ${record.commit.substring(0, record.commit.length < 8 ? record.commit.length : 8)}',
        if (source.pin != null) 'pinned ${_short(source.pin!)}' else 'not pinned',
        if (found?.state == 'pinned') context.t('overlays.pinned'),
      ].join(' · '),
    };
    final profile = layer?.profile;
    // The variables its own manifest sets, not those AOS adds to every overlay's environment.
    final envSet = aosLayer?.manifest['env'] is Map ? (aosLayer!.manifest['env'] as Map).length : 0;
    final applies = <String>[
      if (profile != null) ...[
        if (envSet > 0) '$envSet environment ${envSet == 1 ? 'variable' : 'variables'}',
        if (profile.skills.isNotEmpty) '${profile.skills.length} ${profile.skills.length == 1 ? 'skill' : 'skills'}',
        if (profile.mcp.isNotEmpty) '${profile.mcp.length} MCP ${profile.mcp.length == 1 ? 'server' : 'servers'} (off until allowed)',
        if (profile.contexts.isNotEmpty) 'context',
      ],
    ];
    final options = aosLayer == null ? const <DeclaredOption>[] : declaredOptions(aosLayer.manifest);
    final notApplied = report?.notApplied ?? const <String>[];
    final needs = c.needs[name] ?? const <NeedLine>[];
    final unmet = [for (final line in needs) if (!line.met) line];
    final left = layer == null ? c.leftOutBecause(name) : null;
    final fromStore = record?.catalog != null;
    final on = c.isDefaultOn(name);
    return LoadoutCard(
      key: Key('overlay-detail-$name'),
      leading: icon != null && iconBytes != null
          ? OverlayIcon(name: name, path: icon, bytes: iconBytes, limits: c.config.store.iconLimits)
          : OverlayPlaceholder(name: name, size: 32),
      title: name,
      badge: hasUpdate ? UpdateBadge(key: Key('overlay-update-badge-$name')) : null,
      lines: [
        ?aosLayer?.about['summary'],
        if (hasUpdate && found!.latest != null && record != null)
          context.t('overlays.update_newer', {'latest': shortCommit(found.latest!), 'installed': shortCommit(record.commit)}),
        if (found?.state == 'unreachable')
          context.t('overlays.unreachable', {'why': found?.problem ?? ''}),
        if (left != null) 'Left out: $left',
        if (applies.isNotEmpty) 'Applies: ${applies.join(' · ')}',
        if (left == null && layer != null && applies.isEmpty) 'Applies nothing of its own',
        if (needs.any((line) => line.met)) 'Found on this computer: ${[for (final line in needs) if (line.met) line.key.replaceFirst('runtime.', '')].join(', ')}',
        for (final line in unmet) 'Needs ${line.key.replaceFirst('runtime.', '')}: ${line.how}',
        if (notApplied.isNotEmpty) 'Not applied by ${Brand.name} yet: ${notApplied.join(', ')}',
      ],
      provenance: provenance,
      trailing: Column(crossAxisAlignment: CrossAxisAlignment.end, children: [
        Switch(
          key: Key('overlay-detail-default-$name'),
          value: on,
          onChanged: (value) => unawaited(c.setDefault(name, value)),
        ),
        Text(on ? 'On for new sessions' : 'Off for new sessions',
            key: Key('overlay-default-label-$name'), style: Theme.of(context).textTheme.labelSmall),
      ]),
      footer: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        if (layer != null) ...[
          OverlayKnowledge(
            overlay: name,
            choice: c.config.overlayKb(name),
            hinted: (aosLayer?.manifest['knowledge'] as Map?)?['serve'] == true,
            busy: c.busy != null,
            onChanged: (choice) => unawaited(c.apply(c.config.withOverlayKb(name, choice))),
          ),
          const SizedBox(height: 8),
        ],
        if (options.isNotEmpty)
          Theme(
            data: Theme.of(context).copyWith(dividerColor: Colors.transparent),
            child: ExpansionTile(
              key: Key('overlay-options-$name'),
              tilePadding: EdgeInsets.zero,
              childrenPadding: const EdgeInsets.only(top: 8, bottom: 8),
              expandedCrossAxisAlignment: CrossAxisAlignment.start,
              title: Text('Options (${options.length})', style: Theme.of(context).textTheme.labelLarge),
              children: [
                OverlayOptionsForm(
                  overlay: name,
                  options: options,
                  saved: c.config.overlayOptions(name),
                  busy: c.busy != null,
                  onSave: (values) async {
                    await c.apply(c.config.withOverlayOptions(name, values));
                  },
                ),
              ],
            ),
          ),
        Wrap(spacing: 8, children: [
          for (final offer in {for (final line in unmet) ?line.offer})
            Row(mainAxisSize: MainAxisSize.min, children: [
              TextButton(
                key: Key('overlay-needs-install-$name-$offer'),
                onPressed: widget.runtimes == null && widget.showType == null ? null : () => unawaited(_installRuntime(offer)),
                child: const Text('Install from the Store'),
              ),
              if (widget.runtimes != null) SeeFirstArrow(name: offer, onReview: () => unawaited(_installRuntime(offer, review: true))),
            ]),
          if (unmet.any((line) => line.runs != null) && c.home != null)
            TextButton(
              key: Key('overlay-prepare-$name'),
              onPressed: c.busy != null ? null : () => unawaited(_prepare(name, [for (final line in unmet) ?line.runs])),
              child: const Text('Prepare…'),
            ),
          if (source is GitOverlay && c.home != null)
            if (hasUpdate)
              SplitButton(
                key: Key('overlay-update-split-$name'),
                buttonKey: Key('overlay-update-$name'),
                name: name,
                onPressed: c.busy != null ? null : () => unawaited(_update(name, source)),
                onReview: c.busy != null ? null : () => unawaited(_update(name, source, review: true)),
                icon: const Icon(Icons.arrow_circle_up, size: 18),
                label: Text(context.t('overlays.update')),
              )
            else
              TextButton(
                key: Key('overlay-update-$name'),
                onPressed: c.busy != null ? null : () => unawaited(_update(name, source, review: true)),
                child: Text(context.t('overlays.check_updates')),
              ),
          if (source is GitOverlay && fromStore && c.home != null)
            TextButton(
              key: Key('overlay-remove-$name'),
              onPressed: c.busy != null ? null : () => unawaited(_remove(name, source)),
              child: const Text('Remove…'),
            ),
        ]),
      ]),
    );
  }

  /// Installs the runtime [offer] with the host's plan, at once or after the plan is shown, then asks the host what the overlays need again. With
  /// no programs to install from, shows the Programs type.
  Future<void> _installRuntime(String offer, {bool review = false}) async {
    final runtimes = widget.runtimes;
    if (runtimes == null) {
      widget.showType?.call(programsTypeId);
      return;
    }
    if (!await installRuntime(context, runtimes, offer, review: review)) return;
    await c.refresh();
  }

  static String _short(String digest) => digest.length > 19 ? '${digest.substring(0, 19)}…' : digest;

  /// Brings the overlay [name] to what its source holds now, at once: it is checked and applied as one step, and what the plan would
  /// have asked about (a manifest that changes) is said in a notice. With [review] the check comes first, and the files it would change
  /// are shown for the person to apply or not; that is also what the check button does, which asks only what changed.
  Future<void> _update(String name, GitOverlay source, {bool review = false}) async {
    final home = c.home!;
    if (!review) {
      final text = AppText.of(context);
      var manifest = false;
      await c.run(text('store.update_all_updating', {'name': name}), () async {
        // The pin is the digest of what is installed; the newer tree has another, and applying pins it.
        final update = await home.overlays.check(name, source.pinnedTo(null), catalog: home.overlays.installed(name)?.catalog);
        manifest = [...update.added, ...update.changed].any((path) => path == 'overlay.cfg' || path == 'OVERLAY.md');
        if (update.changesNothing) return;
        final record = await home.overlays.apply(update);
        await c.apply(c.config.withOverlayPin(name, record.digest!));
      });
      if (manifest && mounted) ShellNotices.maybeOf(context)?.show(text('store.notice_line', {'name': name, 'text': text('store.update_all_manifest')}));
      return;
    }
    // The pin is the digest of what is installed; the newer tree has another, and applying pins it.
    final update = await c.run('Checking $name', () => home.overlays.check(name, source.pinnedTo(null), catalog: home.overlays.installed(name)?.catalog));
    if (update == null || !mounted) return;
    final apply = await showSelectableDialog<bool>(context: context, builder: (_) => OverlayUpdateDialog(update: update));
    if (apply != true) return;
    await c.run('Updating $name', () async {
      final record = await home.overlays.apply(update);
      await c.apply(c.config.withOverlayPin(name, record.digest!));
    });
  }

  /// Asks before running what preparing [name] runs, listed as the host says it does.
  Future<void> _prepare(String name, List<String> runs) async {
    final yes = await showSelectableDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text('Prepare $name?'),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            const Text('This runs, outside any agent, on this computer:'),
            const SizedBox(height: 8),
            for (final (index, line) in runs.indexed) Text(oneLine(line), key: Key('overlay-prepare-line-$index')),
          ],
        ),
        actions: [
          TextButton(onPressed: () => Navigator.pop(context, false), child: const Text('Cancel')),
          FilledButton(key: const Key('overlay-prepare-confirm'), onPressed: () => Navigator.pop(context, true), child: const Text('Run')),
        ],
      ),
    );
    if (yes != true) return;
    await c.prepareOverlay(name);
  }

  Future<void> _remove(String name, GitOverlay source) async {
    if (!await confirmRemoval(
      context,
      title: 'Remove $name?',
      body: 'Its files, its fetched history and its entry in ${Brand.configFile} go; agents started after this start without it.',
      cancelLabel: 'Cancel',
      dialogKey: null,
      cancelKey: null,
      confirmKey: const Key('overlay-remove-confirm'),
      selectable: true,
    )) {
      return;
    }
    await c.run('Removing $name', () async {
      final changed = await removeInstalled(c.home!.overlays, c.config, name, source);
      await c.apply(changed);
    });
  }

  // Discover.

  Widget _discover(BuildContext context, List<Widget> head) {
    if (c.home == null) return CardList(header: [...head, const Text('The desktop app fetches catalogs and installs overlays.')]);
    if (c.config.overlayCatalogs.isEmpty) return CardList(header: [...head, NoCatalogs(controller: c)]);
    final listing = c.listing;
    final inScope = [
      for (final listed in listing?.entries ?? const <ListedEntry>[])
        if (view.catalogs.isEmpty || view.catalogs.contains(listed.label)) listed,
    ];
    final shown = [
      for (final listed in listing?.search(view.query.text, tags: view.tags) ?? const <ListedEntry>[])
        if (view.catalogs.isEmpty || view.catalogs.contains(listed.label)) listed,
    ];
    final scope = [for (final loaded in c.loaded) if (loaded.catalog != null && (view.catalogs.isEmpty || view.catalogs.contains(loaded.label))) loaded];
    final text = Theme.of(context).textTheme;
    final filtered = view.tags.isNotEmpty || view.query.text.isNotEmpty;
    return CardList(
      header: [
        ...head,
        ...sourceNotes(c, only: view.catalogs),
        if (c.loadingCatalogs) const LinearProgressIndicator(),
        if (scope.isNotEmpty)
          StoreBanner(
            specs: bannersFor(
              noun: 'overlays',
              title: 'Overlays',
              scope: scope,
              items: [for (final listed in inScope) _bannerItem(listed)],
              showTag: (tag) {
                view.tags
                  ..clear()
                  ..add(tag);
                view.changed();
              },
            ),
            iconLimits: c.config.store.iconLimits,
            mark: StoreType.overlays.icon,
          ),
        Padding(
          padding: const EdgeInsets.only(bottom: 8),
          child: Row(children: [
            Text(filtered ? 'Matching overlays' : 'Top overlays', style: text.titleMedium),
            const SizedBox(width: 8),
            Chip(key: const Key('store-count'), label: Text('${shown.length}'), visualDensity: VisualDensity.compact),
            const Spacer(),
            if (filtered)
              TextButton(
                key: const Key('store-show-all'),
                onPressed: () {
                  view.tags.clear();
                  view.query.clear();
                  view.changed();
                },
                child: const Text('Show all →'),
              ),
          ]),
        ),
        if (!c.loadingCatalogs && shown.isEmpty)
          Text(
            filtered
                ? 'Nothing listed matches.'
                : view.catalogs.isEmpty
                    ? 'No catalog lists an overlay.'
                    : '${view.catalogs.first} lists no overlays.',
            key: const Key('overlays-nothing'),
          ),
      ],
      cards: [for (final listed in shown) _tile(context, listed, c.listing!.catalogOf(listed))],
    );
  }

  BannerItem _bannerItem(ListedEntry listed) => BannerItem(
    name: listed.entry.name,
    catalog: listed.label,
    iconPath: listed.entry.about['icon'] as String?,
    iconBytes: c.listing!.catalogOf(listed).icons[listed.entry.name]?.bytes,
    tags: [for (final tag in (listed.entry.about['tags'] as List?) ?? const []) '$tag'],
    open: () => unawaited(_open(listed)),
  );

  final _installing = <String>{};

  Widget _tile(BuildContext context, ListedEntry listed, LoadedCatalog catalog) {
    final entry = listed.entry;
    final icon = catalog.icons[entry.name];
    final key = '${listed.label}/${entry.name}';
    final updating = _updatingOf(entry);
    return StoreTile(
      key: Key('store-entry-${listed.label}-${entry.name}'),
      leading: StillIcon(name: entry.name, path: entry.about['icon'] as String?, bytes: icon?.bytes, size: 48,
          limits: c.config.store.iconLimits),
      title: listed.shown,
      summary: entry.about['summary'] as String?,
      by: '${publisherOf(listed)} · ${listed.label}',
      needs: needsOf(catalog.facts['overlay:${entry.name}']),
      installed: isInstalled(c.config, entry),
      busy: _installing.contains(key) || (updating != null && c.busy != null),
      installKey: Key('store-entry-install-${listed.label}-${entry.name}'),
      updateKey: Key('store-entry-update-${listed.label}-${entry.name}'),
      onUpdate: updating == null || c.busy != null ? null : () => unawaited(_update(updating.$1, updating.$2)),
      onOpen: () => unawaited(_open(listed)),
      onInstall: c.home == null || c.busy != null ? null : () => unawaited(_quickInstall(listed)),
      // What the arrow shows first is the page: what the overlay holds, its pin and what it needs, with an Install of its own.
      onReview: c.home == null || c.busy != null ? null : () => unawaited(_open(listed)),
    );
  }

  /// The name and source of the installed overlay this catalog entry is, when its source holds an update; null otherwise.
  (String, GitOverlay)? _updatingOf(CatalogEntry entry) {
    final String? name;
    try {
      name = isInstalled(c.config, entry) ? namedAs(c.config, installName(entry)) : null;
    } on StoreRefusal {
      return null;
    }
    final source = name == null ? null : c.config.overlays[name];
    if (name == null || source is! GitOverlay || !(c.availability[name]?.available ?? false)) return null;
    return (name, source);
  }

  /// Installs from the tile, through the path the page takes. What needs a look first (a pin that moved or does not match,
  /// skills to fetch, an overlay Canoa would leave out) opens the page instead, and nothing is installed.
  Future<void> _quickInstall(ListedEntry listed) async {
    final home = c.home!;
    final entry = listed.entry;
    final key = '${listed.label}/${entry.name}';
    final String name;
    final GitOverlay source;
    try {
      name = installName(entry);
      source = installSource(entry);
    } on StoreRefusal {
      return _open(listed);
    }
    setState(() => _installing.add(key));
    var needsLook = false;
    try {
      await c.run('Installing $name', () async {
        final named = namedAs(c.config, name) ?? name;
        final preview = await previewOverlay(home.overlays, named, source,
            os: home.os,
            catalogPin: entry.pin, catalog: listed.label, iconLimits: c.config.store.iconLimits, catalogs: skillCatalogs(c.loaded),
            others: await installedManifests(home, c.config, except: named), skillPins: c.config.skillPins);
        if (!preview.installable || pinMoved(c.config, preview) != null || (preview.skills?.isEmpty == false)) {
          needsLook = true;
          await discardPreview(home.overlays, preview.name);
          return;
        }
        await c.apply(await installPreview(home.overlays, c.config, preview, catalog: listed.label));
        if (preview.prepares.isNotEmpty) {
          // The files stay installed when preparing fails; the loadout's problem line says what was not done.
          try {
            await home.overlays.prepare(preview.name);
          } on OverlayException catch (error) {
            throw OverlayException('installed, but preparing it failed: ${error.message}');
          }
        }
      });
    } finally {
      if (mounted) setState(() => _installing.remove(key));
    }
    if (needsLook && mounted) await _open(listed);
  }

  Future<void> _open(ListedEntry listed) async {
    unawaited(c.readEntry(listed));
    final saved = await Navigator.of(context).push<CanoaConfig>(selectablePage(
      builder: (_) => OverlayPage(
        listed: listed,
        catalog: c.listing!.catalogOf(listed),
        config: c.config,
        home: c.home,
        onSave: c.apply,
        catalogs: skillCatalogs(c.loaded),
        contents: c.contents,
        onOpenView: c.onOpenView,
        onAllowExtension: widget.onAllowExtension,
      ),
    ));
    if (saved != null) await c.adopt(saved);
  }
}

/// One line for each catalog the host could not read now: a catalog whose last copy is shown, with why it is old, and one with
/// no copy, with why.
List<Widget> sourceNotes(LoadoutController c, {Set<String> only = const {}}) => [
  for (final catalog in c.loaded)
    if (only.isEmpty || only.contains(catalog.label))
    if (catalog.problem ?? catalog.staleBecause case final why?)
      Padding(
        key: Key('store-source-note-${catalog.label}'),
        padding: const EdgeInsets.only(bottom: 4),
        child: Text(
          catalog.catalog == null
              ? oneLine('${catalog.label}: $why')
              : oneLine('${catalog.label}: showing the last copy, since it could not be refreshed: $why'),
        ),
      ),
];

/// The installed overlays whose source holds something newer: each is checked as the Update button checks it and applied the same
/// way, pinned to the digest of what was fetched. What needs the person's eye (a manifest that changes) is said in the plan.
List<UpdateCandidate> overlayUpdates(LoadoutController c, AppText text) {
  final home = c.home;
  if (home == null) return const [];
  return [
    for (final name in c.updatable)
      if (c.config.overlays[name] case final GitOverlay source)
        UpdateCandidate(
          id: name,
          title: name,
          from: home.overlays.installed(name)?.commit == null ? null : shortCommit(home.overlays.installed(name)!.commit),
          to: c.availability[name]?.latest == null ? null : shortCommit(c.availability[name]!.latest!),
          plan: () async {
            final current = c.config.overlays[name];
            final checkSource = current is GitOverlay ? current : source;
            final update = await home.overlays.check(name, checkSource.pinnedTo(null), catalog: home.overlays.installed(name)?.catalog);
            final manifest = [...update.added, ...update.changed].any((path) => path == 'overlay.cfg' || path == 'OVERLAY.md');
            return UpdateItem(
              from: update.from == null ? null : shortCommit(update.from!),
              to: shortCommit(update.commit),
              target: '${update.commit}\n${update.digest}',
              changes: [
                update.changesNothing
                    ? text('store.update_all_nothing_changes')
                    : text('store.update_all_files', {'added': update.added.length, 'changed': update.changed.length, 'removed': update.removed.length}),
              ],
              details: [
                for (final path in update.added) '+ $path',
                for (final path in update.changed) '~ $path',
                for (final path in update.removed) '- $path',
              ],
              attention: [if (manifest) text('store.update_all_manifest')],
              run: (run) async {
                if (update.changesNothing) return;
                run.say(text('store.update_all_applying', {'name': name}));
                final record = await home.overlays.apply(update);
                if (await c.apply(c.config.withOverlayPin(name, record.digest!)) == null) {
                  throw OverlayException(c.problem ?? text('store.update_all_unsaved'));
                }
              },
            );
          },
        ),
  ];
}
