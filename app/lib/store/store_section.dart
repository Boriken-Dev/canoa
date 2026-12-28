import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../surfaces/a2ui/overlay_views.dart' show OpenOverlayView;
import 'package:flutter/scheduler.dart';

import '../config/canoa_config.dart';
import '../shell/page_handles.dart' show StoreHandle;
import '../l10n/app_text.dart';
import '../loadout/loadout_controller.dart';
import '../loadout/mcp_registry.dart';
import '../profile/profile_home.dart';
import '../selectable.dart';
import '../shell/layout_controls.dart';
import '../shell/shell.dart' show ShellScope;
import 'overlay_page.dart' show AllowOverlayExtension, SaveConfig, oneLine, shownTags;
import 'programs.dart';
import 'overlay_needs.dart';
import 'programs_view.dart';
import 'catalog_types.dart' show CatalogRead, CatalogTypesRead;
import 'store_catalogs.dart';
import 'store_extension.dart';
import 'store_index.dart';
import 'store_jobs.dart';
import 'store_mcps.dart';
import 'contents_reader.dart';
import 'contents_storage.dart';
import 'store.dart' show LoadedCatalog;
import 'store_overlays.dart';
import 'store_runtimes.dart' show programsTypeId;
import 'store_selection.dart';
import 'store_skills.dart';
import 'store_update_all.dart';
import 'store_update_all_view.dart';
import 'store_view.dart';

/// The Store: what an agent can be given, by type (**Overlays**, **Skills**, **Agents**, **MCP servers**, and those extensions add), each with what is
/// installed and a place to discover more, behind one toolbar. An entry is shown before it is installed (what it holds, where it
/// comes from, the digest it is pinned to), and nothing in the Store runs anything on being installed.
class StoreSection extends StatefulWidget {
  const StoreSection({
    super.key,
    required this.config,
    required this.home,
    required this.onSave,
    this.agents = const [],
    this.programs,
    this.findProgram,
    this.overlayNeeds,
    this.embedded = false,
    this.index,
    this.catalogTypes,
    this.readCatalog,
    this.now,
    this.selection,
    this.contentsStorage,
    this.contentsReader,
    this.onOpenView,
    this.onAllowExtension,
    this.readAhead = true,
    this.extensionTypes = const [],
    this.runtimes,
    this.jobs,
    this.rereadEvery = const Duration(minutes: 1),
    this.rereadWhileChecking = const Duration(seconds: 3),
  });

  /// How often the page reads the host's index again, and how soon again while a source is being asked; see [LoadoutController].
  final Duration rereadEvery, rereadWhileChecking;

  /// Whether the page is a section of the shell, which never pops: what it changes is saved as it is changed.
  final bool embedded;

  final CanoaConfig config;

  /// Where overlays install and catalogs are fetched; none in a web build.
  final ProfileHome? home;
  final SaveConfig onSave;

  /// The agents an MCP server is allowed or turned off for.
  final List<String> agents;

  /// The programs the connected host's Store keeps; none where that host does not grant them, which hides the Agents type.
  final ProgramStores? programs;

  final FindProgram? findProgram;

  /// Asks the host what an installed overlay needs of this computer; none where the app has no host.
  final OverlayNeeds? overlayNeeds;

  /// The host's catalog index; none where the app has no host, which leaves the catalogs empty.
  final CatalogIndex? index;

  /// Asks the host what each Store type that reads catalogs calls them and which sources can add one; none where the app has no host.
  final CatalogTypesRead? catalogTypes;

  /// Reads a catalog of Skills or MCP servers a program or an extension generates, through the host; none where the app has no host.
  final CatalogRead? readCatalog;

  /// The clock the "updated … ago" line reads; the time of day when null.
  final DateTime Function()? now;

  /// The type the section's index chose; none where the section has no index, which then shows its types as tabs.
  final StoreSelection? selection;

  /// Where what was read of every entry is kept between runs; none keeps it only while the app runs.
  final ContentsStorage? contentsStorage;

  /// Reads what the entries provide, which the host does; none leaves entries unread.
  final ContentsReader? contentsReader;

  /// Draws a view an overlay ships in the open conversation; none where there is no conversation to draw in.
  final OpenOverlayView? onOpenView;
  final AllowOverlayExtension? onAllowExtension;

  /// Whether the catalogs' entries are read for what they provide when the catalogs are read.
  final bool readAhead;

  /// The store types extensions add, listed after the built-in ones.
  final List<ExtensionStoreType> extensionTypes;

  /// The runtimes the host's Store installs, which an overlay's unmet need is installed from; none where the host does not grant
  /// installing programs.
  final ProgramStores? runtimes;

  /// Tracks a minimized Update all run in the tasks area, whether or not [programs] is granted.
  final StoreJobs? jobs;

  @override
  State<StoreSection> createState() => StoreSectionState();
}

class StoreSectionState extends State<StoreSection> with TickerProviderStateMixin implements StoreHandle {
  @override
  Future<void> adopt(CanoaConfig config) => controller.adopt(config);

  late final LoadoutController controller = LoadoutController(
    config: widget.config,
    home: widget.home,
    save: widget.onSave,
    agents: widget.agents,
    findProgram: widget.findProgram,
    overlayNeeds: widget.overlayNeeds,
    index: widget.index,
    catalogTypes: widget.catalogTypes,
    readCatalog: widget.readCatalog,
    contentsStorage: widget.contentsStorage,
    contentsReader: widget.contentsReader,
    onOpenView: widget.onOpenView,
    now: widget.now,
    readAhead: widget.readAhead,
    rereadEvery: widget.rereadEvery,
    rereadWhileChecking: widget.rereadWhileChecking,
  )..addListener(_changed);

  /// What each type's toolbar holds, by the type's id.
  final views = <String, StoreView>{};

  /// The ids of the types, in the order of the index: the built-in ones, then those extensions add.
  late List<String> types = _typesFor(widget.programs, widget.extensionTypes);
  late TabController tabs = TabController(length: types.length, vsync: this, initialIndex: _indexOf(selection?.selected))
    ..addListener(_changed);

  static List<String> _typesFor(ProgramStores? programs, List<ExtensionStoreType> extensions) => [
    StoreType.overlays.id,
    StoreType.skills.id,
    if (programs != null) StoreType.agents.id,
    StoreType.mcps.id,
    for (final extension in extensions)
      if (StoreType.values.every((type) => type.id != extension.id)) extension.id,
  ];

  int _indexOf(String? id) => id == null ? 0 : types.indexOf(id).clamp(0, types.length - 1);

  DateTime _now() => (widget.now ?? DateTime.now)();

  StoreSelection? get selection => widget.selection;

  /// The id of the type shown.
  String get type => types[tabs.index.clamp(0, types.length - 1)];
  StoreView get view => viewOf(type);

  /// The toolbar state of the type [id]. With an index to choose by, a catalog-backed type opens on what the catalogs offer.
  StoreView viewOf(String id) => views.putIfAbsent(id, () {
    final made = StoreView(id)..addListener(_viewChanged);
    if (selection != null && (id == StoreType.overlays.id || id == StoreType.skills.id)) made.discover = true;
    if (id == StoreType.skills.id && made.discover) scheduleMicrotask(_offerSkills);
    return made;
  });

  StoreType? _builtin(String id) => StoreType.values.where((type) => type.id == id).firstOrNull;
  ExtensionStoreType? _extension(String id) => widget.extensionTypes.where((type) => type.id == id).firstOrNull;
  String _labelOf(String id) => _builtin(id)?.label ?? _extension(id)?.label ?? id;
  IconData _iconOf(String id) => _builtin(id)?.icon ?? _extension(id)?.icon ?? Icons.extension_outlined;

  @override
  void initState() {
    super.initState();
    unawaited(controller.load());
    for (final id in types) {
      viewOf(id);
    }
    // The host asks the publishers again by itself; this reads what it holds, so the line under the toolbar follows it.
    _programsWatch = Timer.periodic(const Duration(minutes: 1), (_) {
      if (widget.programs case final programs? when !programs.loading) unawaited(programs.refresh());
    });
    widget.programs?.addListener(_changed);
    // What holds an update is counted in the index before its page is opened, so the newest versions are asked for now (the host
    // answers from what it kept, and asks a publisher only when that is old).
    unawaited(widget.programs?.refresh(latest: true));
    for (final type in widget.extensionTypes) {
      if (type.updates != null) unawaited(type.load?.call());
    }
    _typeChanges = _merged(widget.extensionTypes)?..addListener(_changed);
    selection?.addListener(_selectionChanged);
    selection?.onUpdateAll = () => unawaited(_updateAll(null));
    selection?.onReviewUpdateAll = () => unawaited(_updateAll(null, review: true));
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _publish();
    });
  }

  Timer? _programsWatch;

  /// Tells when what any extension type lists changed.
  Listenable? _typeChanges;

  static Listenable? _merged(List<ExtensionStoreType> types) {
    final each = [for (final type in types) ?type.changes];
    return each.isEmpty ? null : Listenable.merge(each);
  }

  @override
  void didUpdateWidget(StoreSection oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.extensionTypes != widget.extensionTypes) {
      _typeChanges?.removeListener(_changed);
      _typeChanges = _merged(widget.extensionTypes)?..addListener(_changed);
    }
    if (oldWidget.selection != widget.selection) {
      oldWidget.selection?.removeListener(_selectionChanged);
      oldWidget.selection?.onUpdateAll = null;
      oldWidget.selection?.onReviewUpdateAll = null;
      widget.selection?.addListener(_selectionChanged);
      widget.selection?.onUpdateAll = () => unawaited(_updateAll(null));
      widget.selection?.onReviewUpdateAll = () => unawaited(_updateAll(null, review: true));
    }
    final programsChanged = oldWidget.programs != widget.programs;
    if (programsChanged) {
      oldWidget.programs?.removeListener(_changed);
      widget.programs?.addListener(_changed);
    }
    final next = _typesFor(widget.programs, widget.extensionTypes);
    if (next.length != types.length || [for (var i = 0; i < next.length; i++) next[i] != types[i]].any((differs) => differs)) {
      final keep = type;
      tabs.dispose();
      types = next;
      for (final id in types) {
        viewOf(id);
      }
      tabs = TabController(length: types.length, vsync: this, initialIndex: _indexOf(selection?.selected ?? keep))..addListener(_changed);
    }
  }

  /// Redraws. A type that asks the host as it first appears changes its programs while the frame is still being built, so
  /// the redraw then waits for the next frame.
  void _changed() {
    if (!mounted) return;
    if (SchedulerBinding.instance.schedulerPhase == SchedulerPhase.persistentCallbacks) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) {
          setState(() {});
          _publish();
        }
      });
    } else {
      setState(() {});
      _publish();
    }
  }

  /// Tells the index which types there are and how much of each.
  void _publish() => selection?.publish([
    for (final id in types)
      StoreTypeRow(
        id: id,
        label: _labelOf(id),
        icon: _iconOf(id),
        image: _extension(id)?.image,
        installed: _installedCount(id),
        available: _discoverCount(id),
        updates: _candidates(id, AppText.english).length,
      ),
  ]);

  /// Shows the type [id], as the index does when it is chosen there; a type this section does not list is left alone.
  void _showType(String id) {
    if (!types.contains(id)) return;
    selection?.select(id);
    final index = _indexOf(id);
    if (tabs.index != index) tabs.index = index;
  }

  /// The type chosen in the index is the one shown.
  void _selectionChanged() {
    if (!mounted) return;
    final index = _indexOf(selection?.selected);
    if (tabs.index != index) tabs.index = index;
    setState(() {});
  }

  /// Reads the source Canoa offers the first time the Skills type shows Discover.
  void _offerSkills() {
    final skills = views[StoreType.skills.id];
    if (!mounted || skills == null || !skills.discover || skills.source != null || _skillsOffered) return;
    _skillsOffered = true;
    if (controller.offeredSkillSource case final label? when !controller.skillScans.containsKey(label)) {
      unawaited(controller.scanSkillSource(label));
    }
  }

  /// Whether Discover on the Skills type has already asked for the source Canoa offers.
  bool _skillsOffered = false;

  /// A switch to Discover on the MCP servers type reads the registry the first time, and on the Skills type the source Canoa offers.
  void _viewChanged() {
    final mcps = views[StoreType.mcps.id];
    if (mcps != null && mcps.discover && !controller.registryRead && !controller.loadingRegistry) unawaited(controller.loadRegistry());
    _offerSkills();
    _changed();
  }

  @override
  void dispose() {
    _programsWatch?.cancel();
    widget.programs?.removeListener(_changed);
    _typeChanges?.removeListener(_changed);
    selection?.removeListener(_selectionChanged);
    selection?.onUpdateAll = null;
    selection?.onReviewUpdateAll = null;
    controller
      ..removeListener(_changed)
      ..dispose();
    for (final each in views.values) {
      each
        ..removeListener(_viewChanged)
        ..dispose();
    }
    tabs.dispose();
    super.dispose();
  }

  // What each type counts.

  int _installedCount(String id) => switch (_builtin(id)) {
    StoreType.agents => widget.programs?.statuses.where((status) => status.installed).length ?? 0,
    StoreType.overlays => controller.config.overlays.length,
    StoreType.skills => controller.skills.length,
    StoreType.mcps => controller.installedMcp().length,
    null => _extension(id)?.items().where((item) => item.installed).length ?? 0,
  };

  int? _discoverCount(String id) => switch (_builtin(id)) {
    StoreType.agents => widget.programs?.statuses.where((status) => !status.installed).length,
    StoreType.overlays => controller.listing?.entries.length,
    StoreType.skills => null,
    StoreType.mcps => controller.registryRead ? controller.registryEntries.length : null,
    null => _extension(id)?.items().where((item) => !item.installed).length,
  };

  /// What the type [id] holds an update for that the Store can apply: the items Update all plans and applies.
  List<UpdateCandidate> _candidates(String id, AppText text) => switch (_builtin(id)) {
    StoreType.agents => widget.programs == null ? const [] : programUpdates(widget.programs!, text),
    StoreType.overlays => overlayUpdates(controller, text),
    StoreType.skills || StoreType.mcps => const [],
    null => _extension(id)?.updates?.call(text) ?? const [],
  };

  /// Whether an Update all is under way, so a second press while it is does not start another run beside it.
  bool _updatingAll = false;

  /// Updates what the type [id] holds, or every type when null, at once. With [review] the plans are shown for the person to confirm
  /// first.
  Future<void> _updateAll(String? id, {bool review = false}) async {
    if (_updatingAll) return;
    final text = AppText.of(context);
    List<UpdateCandidate> collect() => id == null
        ? [for (final each in types) ..._candidates(each, text).map((candidate) => candidate.inGroup(_labelOf(each)))]
        : _candidates(id, text);
    final candidates = collect();
    if (candidates.isEmpty) return;
    _updatingAll = true;
    final jobs = widget.jobs ?? widget.programs?.jobs ?? ShellScope.maybeOf(context)?.tasks;
    final run = await showUpdateAll(
      context,
      candidates,
      jobs: jobs,
      review: review,
      moreUpdates: () async {
        if (id == null || id == StoreType.overlays.id) await controller.readUpdates();
        if (id == null || id == StoreType.agents.id || id == programsTypeId) await widget.programs?.refresh(latest: true);
        return collect();
      },
      onEnded: () {
        _updatingAll = false;
        if (mounted) unawaited(controller.readUpdates());
      },
    );
    // A run that was closed before it began (the plans of the menu's entry, cancelled) is not one that goes on.
    _updatingAll = run.phase == UpdatePhase.running;
    if (mounted) await controller.readUpdates();
  }

  /// Whether the Store can update what the type [id] holds: the programs and the overlays, and the types whose library gives updates. The
  /// rest (skills, MCP servers, models, extensions) are installed again to replace them.
  bool _canUpdate(String id) => switch (_builtin(id)) {
    StoreType.agents || StoreType.overlays => true,
    StoreType.skills || StoreType.mcps => false,
    null => _extension(id)?.updates != null,
  };

  /// Why Update all does nothing on the page of [id], or null when it does something.
  String? _updateAllReason(BuildContext context, String id) {
    if (!_canUpdate(id)) return context.t('store.update_all_unsupported', {'type': _labelOf(id)});
    if (controller.busy != null) return context.t('store.update_all_busy');
    if (_candidates(id, AppText.english).isEmpty) return context.t('store.update_all_none');
    return null;
  }

  int get _updates => widget.programs?.statuses.where((status) => status.updateAvailable).length ?? 0;

  /// "Cached · updated 3 min ago", "Stale · updated 2 h ago", or what is happening instead.
  String _statusText(String id) {
    final c = controller;
    switch (_builtin(id)) {
      case StoreType.agents:
        final programs = widget.programs;
        if (programs == null) return '';
        if (programs.loading) return 'Asking the host…';
        final times = [for (final status in programs.statuses) ?status.latestAt];
        if (times.isEmpty) return 'Newest versions not asked yet';
        final oldest = times.reduce((a, b) => a.isBefore(b) ? a : b);
        final latest = [for (final status in programs.statuses) ?status.latest];
        return _lineOf(
          oldest,
          failed: latest.map((each) => each.staleBecause).nonNulls.firstOrNull,
          checking: latest.any((each) => each.refreshing),
        );
      case StoreType.mcps:
        return 'Read live from ${registryShown(c.selectedRegistry)}, not kept';
      case StoreType.overlays:
      case StoreType.skills:
        if (c.index == null || c.home == null) return 'The desktop app reads the catalogs';
        if (c.config.overlayCatalogs.isEmpty) return 'No catalogs yet';
        if (c.loadingCatalogs) return 'Reading the catalogs…';
        final shown = _scoped(id);
        final times = [for (final catalog in shown) ?catalog.checked];
        if (times.isEmpty) return 'Not read yet';
        final oldest = times.reduce((a, b) => a.isBefore(b) ? a : b);
        return _lineOf(
          oldest,
          failed: shown.map((catalog) => catalog.staleBecause).nonNulls.firstOrNull ??
              (shown.any((catalog) => catalog.stale) ? '' : null),
          checking: shown.any((catalog) => catalog.refreshing),
        );
      case null:
        return 'Listed by an extension';
    }
  }

  /// The line for what was last read at [at]: stale with the reason when the last refresh failed ([failed], empty when the host gave no
  /// reason), "checking" while it is asked again, else how old it is. [at] is when it last worked, never when it was last tried.
  String _lineOf(DateTime at, {String? failed, required bool checking}) {
    final age = ageText(_now().difference(at));
    if (failed != null) return context.t('store.status_stale', {'why': failed.isEmpty ? '?' : oneLine(failed), 'age': age});
    return context.t(checking ? 'store.status_checking' : 'store.status_cached', {'age': age});
  }

  /// The catalogs the type [id]'s page is about: the one its filter chose, or every one.
  List<LoadedCatalog> _scoped(String id) {
    final chosen = viewOf(id).catalogs;
    return chosen.isEmpty ? controller.loaded : [for (final catalog in controller.loaded) if (chosen.contains(catalog.label)) catalog];
  }

  bool _staleNow(String id) =>
      (id == StoreType.overlays.id || id == StoreType.skills.id) &&
      _scoped(id).any((catalog) => catalog.stale || catalog.staleBecause != null || catalog.problem != null);

  bool get _canRefresh => switch (_builtin(type)) {
    StoreType.agents => widget.programs?.loading == false,
    StoreType.mcps => !controller.loadingRegistry,
    null => false,
    _ => controller.busy == null && controller.home != null && controller.index != null && !controller.loadingCatalogs,
  };

  void _refresh() {
    switch (_builtin(type)) {
      case StoreType.agents:
        unawaited(widget.programs?.refresh(latest: true, force: true));
      case StoreType.mcps:
        unawaited(controller.loadRegistry(search: viewOf(StoreType.mcps.id).query.text));
      default:
        unawaited(controller.load(again: true));
    }
  }

  /// The settings of the type being shown: its own catalogs, and what only it has beside them.
  void _openSettings() {
    final current = type;
    final builtin = _builtin(current);
    Navigator.of(context).push<void>(selectablePage(
      builder: (_) => StoreSettingsPage(
        controller: controller,
        type: current,
        title: _labelOf(current),
        loadedDetail: builtin == StoreType.overlays,
        extras: [if (builtin == StoreType.skills) SkillsSearchSwitch(controller: controller)],
      ),
    ));
  }

  /// A catalog the person removed can still be the chosen filter of [id]'s page, where it would hide every entry and leave no
  /// chip to undo it: it is forgotten, and the tags chosen in it with it.
  void _forgetGoneCatalogs(String id) {
    final view = viewOf(id);
    // A skill source the person removed is no longer the one Skills reads: it goes back to the catalogs.
    if (view.source case final source? when !controller.skillSources.containsKey(source) && !controller.generatedSkillSources.contains(source) && !(source == skillsSearchSource && controller.skillsSearch != null)) view.source = null;
    if (view.catalogs.isEmpty) return;
    final extension = _extension(id);
    final present = extension != null
        ? {for (final item in extension.items()) item.catalog}
        : {...controller.config.overlayCatalogs.keys, for (final loaded in controller.loaded) loaded.label};
    if (view.catalogs.every(present.contains)) return;
    view.catalogs.removeWhere((label) => !present.contains(label));
    view.tags.clear();
  }

  @override
  Widget build(BuildContext context) {
    final current = type;
    _forgetGoneCatalogs(current);
    final indexed = selection != null;
    return PopScope(
      canPop: widget.embedded,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop) Navigator.of(context).pop(controller.config);
      },
      // The page is one selection area: every name, description, address and version in it can be selected and copied, while its
      // buttons, switches and fields work as they do.
      child: Selectable(
        child: Scaffold(
          appBar: AppBar(
            leading: widget.embedded ? ShellScope.menuButton(context) : null,
            automaticallyImplyLeading: !widget.embedded,
            title: Text(indexed ? _labelOf(current) : 'Store', key: const Key('store-title')),
            actions: [?_layoutControls(context)],
            // With the index beside it the type is chosen there; a Store on its own page has these tabs instead.
            bottom: indexed
                ? null
                : TabBar(
                    key: const Key('store-tabs'),
                    controller: tabs,
                    tabs: [
                      for (final each in types)
                        if (each == StoreType.agents.id)
                          Tab(
                            key: const Key('store-tab-agents'),
                            child: Badge(
                              key: const Key('store-updates-badge'),
                              isLabelVisible: _updates > 0,
                              label: Text('$_updates'),
                              offset: const Offset(10, -6),
                              child: Text('Agents ${_installedCount(each)}'),
                            ),
                          )
                        else if (each == StoreType.overlays.id && controller.updatable.isNotEmpty)
                          Tab(
                            key: Key('store-tab-$each'),
                            child: Badge(
                              key: const Key('overlays-updates-badge'),
                              label: Text('${controller.updatable.length}'),
                              offset: const Offset(10, -6),
                              child: Text('${_labelOf(each)} ${_installedCount(each)}'),
                            ),
                          )
                        else
                          Tab(key: Key('store-tab-$each'), text: '${_labelOf(each)} ${_installedCount(each)}'),
                    ],
                  ),
          ),
          body: Column(children: [
            _toolbar(context, current),
            if (controller.busy != null) const LinearProgressIndicator(),
            Expanded(
              child: TabBarView(
                controller: tabs,
                physics: indexed ? const NeverScrollableScrollPhysics() : null,
                children: [
                  for (final each in types)
                    switch (_builtin(each)) {
                      StoreType.agents => AgentsBody(programs: widget.programs!, view: viewOf(each)),
                      StoreType.overlays => OverlaysBody(
                        controller: controller, view: viewOf(each), showType: _showType, runtimes: widget.runtimes,
                        onAllowExtension: widget.onAllowExtension,
                      ),
                      StoreType.skills => SkillsBody(controller: controller, view: viewOf(each)),
                      StoreType.mcps => McpsBody(controller: controller, view: viewOf(each)),
                      null => ExtensionBody(type: _extension(each)!, view: viewOf(each), config: controller.config),
                    },
                ],
              ),
            ),
          ]),
        ),
      ),
    );
  }

  /// The index toggle at the header's right, where the layout controls are; none without an index or in a drawer.
  Widget? _layoutControls(BuildContext context) {
    final scope = ShellScope.maybeOf(context);
    if (widget.selection == null || scope == null || ShellScope.narrow(context)) return null;
    return Padding(
      padding: const EdgeInsets.only(right: 8),
      child: LayoutToggles(layout: scope.layout, section: 'store', hasIndex: true, hasRight: false, hasBottom: false, menu: false),
    );
  }

  Widget _toolbar(BuildContext context, String current) {
    final view = viewOf(current);
    final text = Theme.of(context).textTheme;
    final scheme = Theme.of(context).colorScheme;
    final builtin = _builtin(current);
    final updates = builtin == StoreType.agents ? _updates : 0;
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 12, 16, 0),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Wrap(spacing: 12, runSpacing: 8, crossAxisAlignment: WrapCrossAlignment.center, children: [
          if (builtin != null)
            InstalledOrDiscover(
              section: current,
              discover: view.discover,
              installedCount: _installedCount(current),
              discoverCount: _discoverCount(current),
              onChanged: (value) => view.discover = value,
            ),
          SizedBox(
            width: 320,
            child: TextField(
              key: const Key('store-search'),
              controller: view.query,
              decoration: InputDecoration(
                prefixIcon: const Icon(Icons.search),
                labelText: 'Search ${_labelOf(current).toLowerCase()}',
                isDense: true,
              ),
              onChanged: (_) => view.changed(),
              onSubmitted: (_) {
                if (builtin == StoreType.mcps && view.discover) unawaited(controller.loadRegistry(search: view.query.text));
              },
            ),
          ),
          UpdateAllButton(
            count: _candidates(current, AppText.english).length,
            reason: _updateAllReason(context, current),
            onPressed: () => unawaited(_updateAll(current)),
            onReview: () => unawaited(_updateAll(current, review: true)),
          ),
          IconButton(
            key: const Key('store-refresh'),
            tooltip: switch (builtin) {
              StoreType.agents => 'Check for updates',
              StoreType.mcps => 'Ask the registry again',
              _ => 'Fetch the catalogs again',
            },
            onPressed: _canRefresh ? _refresh : null,
            icon: const Icon(Icons.refresh),
          ),
          if (controller.home != null)
            IconButton(
              key: const Key('store-settings'),
              tooltip: 'Store settings',
              onPressed: _openSettings,
              icon: const Icon(Icons.tune),
            ),
        ]),
        const SizedBox(height: 4),
        Text(
          _statusText(current),
          key: const Key('store-status'),
          style: text.bodySmall?.copyWith(color: _staleNow(current) ? scheme.error : scheme.onSurfaceVariant),
        ),
        ..._filters(context, current, view, updates),
      ]),
    );
  }

  /// The catalogs an overlay, a skill or an extension's item may come from, as "All" and one chip for each.
  Widget? _catalogFilter(StoreView view, List<String> labels) {
    if (labels.length < 2) return null;
    return Wrap(spacing: 6, runSpacing: 6, crossAxisAlignment: WrapCrossAlignment.center, children: [
      ChoiceChip(
        key: const Key('catalog-filter-all'),
        label: const Text('All catalogs'),
        selected: view.catalogs.isEmpty,
        onSelected: (_) {
          view.catalogs.clear();
          view.changed();
        },
      ),
      for (final label in labels)
        ChoiceChip(
          key: Key('catalog-filter-$label'),
          label: Text(label),
          selected: view.catalogs.contains(label),
          onSelected: (_) {
            // A tag is of the catalog it was picked in.
            view.tags.clear();
            view.catalogs
              ..clear()
              ..add(label);
            view.changed();
          },
        ),
    ]);
  }

  /// A page's catalogs and tags, and Installed's updates.
  List<Widget> _filters(BuildContext context, String current, StoreView view, int updates) {
    final chips = <Widget>[];
    final builtin = _builtin(current);
    if (builtin == StoreType.agents && !view.discover && updates > 0) {
      chips.add(FilterChip(
        key: const Key('agents-updates-filter'),
        label: Text('Updates $updates'),
        selected: view.updatesOnly,
        onSelected: (on) {
          view.updatesOnly = on;
          view.changed();
        },
      ));
    }
    Widget? byCatalog;
    if (builtin == StoreType.overlays || builtin == StoreType.skills) {
      byCatalog = _catalogFilter(view, [for (final catalog in controller.loaded) catalog.label]);
    } else if (_extension(current) case final extension?) {
      byCatalog = _catalogFilter(view, {for (final item in extension.items()) item.catalog}.toList());
    }
    if (builtin == StoreType.overlays && view.discover && controller.config.overlayCatalogs.isNotEmpty) {
      if (controller.listing case final listing? when listing.tags.isNotEmpty) {
        // The tags of the chosen catalog only: another catalog's tag would find nothing here.
        for (final tag in {...listing.topTags(shownTags, catalogs: view.catalogs), ...view.tags}) {
          chips.add(FilterChip(
            key: Key('store-tag-$tag'),
            label: Text(tag),
            selected: view.tags.contains(tag),
            onSelected: (on) {
              on ? view.tags.add(tag) : view.tags.remove(tag);
              view.changed();
            },
          ));
        }
      }
    }
    return [
      if (byCatalog != null) ...[const SizedBox(height: 8), byCatalog],
      if (chips.isNotEmpty) ...[
        const SizedBox(height: 8),
        Wrap(spacing: 6, runSpacing: 6, crossAxisAlignment: WrapCrossAlignment.center, children: chips),
      ],
    ];
  }
}

/// Installed and Available, and the counts of each.
class InstalledOrDiscover extends StatelessWidget {
  const InstalledOrDiscover({super.key, required this.section, required this.discover, required this.installedCount,
      required this.discoverCount, required this.onChanged});

  /// The type's name, for the keys.
  final String section;
  final bool discover;
  final int installedCount;
  final int? discoverCount;
  final ValueChanged<bool> onChanged;

  @override
  Widget build(BuildContext context) => SegmentedButton<bool>(
    key: Key('$section-switch'),
    showSelectedIcon: false,
    segments: [
      ButtonSegment(value: false, label: Text(context.t('store.tab_installed', {'count': installedCount}), key: Key('$section-installed'))),
      ButtonSegment(
        value: true,
        label: Text(
          discoverCount == null ? context.t('store.tab_available') : context.t('store.tab_available_count', {'count': discoverCount}),
          key: Key('$section-discover'),
        ),
      ),
    ],
    selected: {discover},
    onSelectionChanged: (chosen) => onChanged(chosen.first),
  );
}
