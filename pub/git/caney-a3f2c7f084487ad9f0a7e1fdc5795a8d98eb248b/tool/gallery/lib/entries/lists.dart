import 'dart:convert';

import 'package:caney/caney.dart';
import 'package:material_ui/material_ui.dart';

import '../entry.dart';

const listEntries = [
  GalleryEntry(
    'table',
    'Table',
    widgets: {'ItemTable'},
    builder: table,
    size: Size(900, 260),
    padded: false,
  ),
  GalleryEntry(
    'table_filters',
    'Filters over a table',
    widgets: {'TableFilterBar'},
    builder: tableFilters,
    size: Size(800, 340),
    padded: false,
  ),
  GalleryEntry(
    'list_page',
    'A list page, on a phone too',
    widgets: {
      'PageAction',
      'HintButton',
      'ChoiceStrip',
      'TableFilterBar',
      'ItemTable',
      'BadgeRow',
    },
    builder: listPage,
    size: Size(900, 420),
    padded: false,
  ),
  GalleryEntry(
    'brief_cards',
    'Brief cards',
    widgets: {'BriefCard'},
    builder: briefCards,
    size: Size(900, 420),
    padded: false,
  ),
  GalleryEntry(
    'tree',
    'Tree',
    widgets: {'ItemTree', 'SidePane'},
    builder: tree,
    size: Size(300, 420),
    padded: false,
  ),
  GalleryEntry(
    'tree_files',
    'Tree that is asked for',
    widgets: {'ItemTree'},
    builder: treeFiles,
    size: Size(360, 360),
    padded: false,
  ),
  GalleryEntry(
    'tree_viewer',
    'Tree of a document',
    widgets: {'ItemTree'},
    builder: treeViewer,
    size: Size(720, 420),
    padded: false,
  ),
  GalleryEntry(
    'list_detail',
    'List and detail',
    widgets: {'ListDetail', 'SideRow'},
    builder: listDetail,
    size: Size(900, 420),
    padded: false,
  ),
  GalleryEntry(
    'empty',
    'Nothing here',
    widgets: {'EmptyState'},
    builder: empty,
    size: Size(720, 300),
  ),
];

//> table
Widget table(BuildContext context) => Held(
  () => (sort: 'name', up: true, chosen: {'Borealis'}),
  builder: (context, state, set) {
    final rows = [...hosts]
      ..sort(
        (a, b) => state.sort == 'memory'
            ? a.memory.compareTo(b.memory)
            : a.name.compareTo(b.name),
      );
    return ItemTable<Host>(
      rows: state.up ? rows : rows.reversed.toList(),
      rowId: (host) => host.name,
      onOpen: (host) => ShellNotices.maybeOf(context)?.show(host.name),
      menu: menuOf,
      selected: state.chosen,
      onSelected: (to) => set((sort: state.sort, up: state.up, chosen: to)),
      sort: (column: state.sort, ascending: state.up),
      onSort: (column) => set((
        sort: column,
        up: column != state.sort || !state.up,
        chosen: state.chosen,
      )),
      columns: [
        ItemColumn(
          id: 'name',
          label: 'Host',
          sortable: true,
          cell: (_, host) => Text(host.name),
        ),
        ItemColumn(
          id: 'system',
          label: 'System',
          cell: (_, host) => Text(host.system),
        ),
        ItemColumn(
          id: 'memory',
          label: 'Memory',
          width: 110,
          sortable: true,
          atEnd: true,
          cell: (_, host) => Text('${host.memory} GB'),
        ),
        ItemColumn(
          id: 'note',
          label: 'Note',
          flex: 2,
          leaves: 1, // the first to go where there is no room
          cell: (_, host) => host.note.isEmpty ? null : Text(host.note),
        ),
        ItemColumn(
          id: 'actions',
          label: 'Actions',
          width: 80,
          atEnd: true,
          actions: true,
          cell: (_, host) => ToolMenu(
            icon: Icons.more_horiz,
            tooltip: 'More for ${host.name}',
            items: () => menuOf(host),
          ),
        ),
      ],
    );
  },
);

List<ShellMenuItem> menuOf(Host host) => [
  ShellMenuItem(label: 'Restart ${host.name}', onPressed: () {}),
];

typedef Host = ({String name, String system, int memory, String note});

const hosts = <Host>[
  (name: 'Atlas', system: 'Linux', memory: 64, note: 'Builds and tests'),
  (name: 'Borealis', system: 'Windows', memory: 32, note: 'A desk'),
  (name: 'Cygnus', system: 'macOS', memory: 16, note: ''),
  (name: 'Draco', system: 'Linux', memory: 128, note: 'Storage'),
];
//<

//> table_filters
Widget tableFilters(BuildContext context) => Held(
  () => (filters: const TableFilters.empty(), selected: <String>{}),
  builder: (context, state, set) {
    void change(TableFilters filters) =>
        set((filters: filters, selected: state.selected));
    void check(Set<String> selected) =>
        set((filters: state.filters, selected: selected));
    final result = state.filters.apply(
      hosts,
      searchText: (host) => '${host.name} ${host.note}',
      facets: const [TableFacet('system', label: 'System', multiple: true)],
      valuesOf: (host, _) => [host.system],
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        TableFilterBar<Host>(
          filters: state.filters,
          onChanged: change,
          facets: result.facets,
          shown: result.rows.length,
          total: result.total,
          selection: TableSelection(
            rows: result.rows,
            rowId: (host) => host.name,
            selected: state.selected,
            onClear: () => check({}),
            actions: [
              TableAction(
                'Inspect',
                onPressed: (rows) {
                  ShellNotices.maybeOf(context)
                      ?.show(rows.map((row) => row.name).join(', '));
                },
              ),
            ],
          ),
        ),
        Expanded(
          child: ItemTable<Host>(
            rows: result.rows,
            rowId: (host) => host.name,
            selected: state.selected,
            onSelected: check,
            empty: tableFilterEmpty(
              filters: state.filters,
              total: result.total,
              onChanged: change,
            ),
            columns: [
              ItemColumn(
                id: 'host',
                label: 'Host',
                cell: (_, host) => Text(host.name),
              ),
              ItemColumn(
                id: 'system',
                label: 'System',
                cell: (_, host) => Text(host.system),
              ),
            ],
          ),
        ),
      ],
    );
  },
);
//<

//> list_page
Widget listPage(BuildContext context) => Held(
  () => (
    filters: const TableFilters.empty(),
    chosen: <String>{},
    also: <String>{},
    sort: (column: 'name', ascending: true),
  ),
  builder: (context, state, set) {
    final (:filters, :chosen, :also, :sort) = state;
    void change({
      TableFilters? nextFilters,
      Set<String>? nextChosen,
      Set<String>? nextAlso,
      ({String column, bool ascending})? nextSort,
    }) => set((
      filters: nextFilters ?? filters,
      chosen: nextChosen ?? chosen,
      also: nextAlso ?? also,
      sort: nextSort ?? sort,
    ));
    void say(String text) => ShellNotices.maybeOf(context)?.show(text);
    void sortBy(String column) => change(
      nextSort: (
        column: column,
        ascending: column != sort.column || !sort.ascending,
      ),
    );
    final result = filters.apply(
      [
        for (final machine in machines)
          if (machine.kind == null || also.contains(machine.kind)) machine,
      ],
      searchText: (machine) => '${machine.name} ${machine.tags.join(' ')}',
      facets: const [
        TableFacet('system', label: 'System', multiple: true),
        TableFacet('state', label: 'State', multiple: true),
      ],
      valuesOf: (machine, facet) => [
        facet == 'system'
            ? machine.system
            : machine.wrong == null
            ? 'Ready'
            : 'Needs care',
      ],
    );
    final rows = [...result.rows]
      ..sort(
        (a, b) => sort.column == 'memory'
            ? a.memory.compareTo(b.memory)
            : a.name.compareTo(b.name),
      );
    final columns = <ItemColumn<Machine>>[
      ItemColumn(
        id: 'name',
        label: 'Name',
        sortable: true,
        cell: (_, machine) => Text(machine.name),
      ),
      ItemColumn(
        id: 'system',
        label: 'System',
        cell: (_, machine) => Text(machine.system),
      ),
      ItemColumn(
        id: 'memory',
        label: 'Memory',
        width: 100,
        sortable: true,
        atEnd: true,
        cell: (_, machine) => Text('${machine.memory} GB'),
      ),
      ItemColumn(
        id: 'tags',
        label: 'Tags',
        flex: 2,
        cell: (context, machine) =>
            BadgeRow(children: [for (final tag in machine.tags) Tag(tag)]),
      ),
    ];
    return PageAction(
      label: 'New machine',
      icon: Icons.add,
      onPressed: () => say('New machine'),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsetsDirectional.fromSTEB(12, 4, 12, 0),
            child: Row(
              children: [
                Flexible(
                  child: Text(
                    'Machines',
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: Theme.of(context).textTheme.titleLarge,
                  ),
                ),
                const HintButton(
                  about: 'Machines',
                  text:
                      'The computers that run your jobs. One that is off is '
                      'woken when a job needs it.',
                ),
              ],
            ),
          ),
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 8),
            child: ChoiceStrip<String>.several(
              label: 'Show also',
              options: const [
                SegmentOption(value: 'virtual', label: 'Virtual'),
                SegmentOption(value: 'retired', label: 'Retired'),
              ],
              chosen: also,
              onChanged: (next) => change(nextAlso: next),
            ),
          ),
          TableFilterBar<Machine>(
            filters: filters,
            onChanged: (next) => change(nextFilters: next),
            facets: result.facets,
            shown: rows.length,
            total: result.total,
            columns: columns,
            sort: sort,
            onSort: sortBy,
            tools: [
              ToolButton(
                icon: Icons.refresh,
                tooltip: 'Refresh',
                onPressed: () => say('Refreshed'),
              ),
            ],
            selection: TableSelection(
              rows: rows,
              rowId: (machine) => machine.name,
              selected: chosen,
              onClear: () => change(nextChosen: {}),
              actions: [
                TableAction(
                  'Restart',
                  onPressed: (rows) =>
                      say(rows.map((machine) => machine.name).join(', ')),
                ),
              ],
            ),
          ),
          Expanded(
            child: ItemTable<Machine>(
              rows: rows,
              rowId: (machine) => machine.name,
              selected: chosen,
              onSelected: (next) => change(nextChosen: next),
              sort: sort,
              onSort: sortBy,
              columns: columns,
              brief: (machine) => ItemBrief(
                name: machine.name,
                wrong: machine.wrong,
                rest: [machine.system, '${machine.memory} GB'],
              ),
              footer: (context, machine) => TextButton(
                onPressed: () => say(machine.name),
                child: const Text('Open'),
              ),
              empty: tableFilterEmpty(
                filters: filters,
                total: result.total,
                onChanged: (next) => change(nextFilters: next),
              ),
            ),
          ),
        ],
      ),
    );
  },
);

//> brief_cards
Widget briefCards(BuildContext context) {
  final look = LookTokens.of(context);
  final label = Theme.of(context).textTheme.bodySmall
      ?.copyWith(color: look.muted);
  Widget pair(String name, String value) => Padding(
    padding: const EdgeInsets.symmetric(vertical: 2),
    child: Row(
      children: [
        Expanded(child: Text(name, style: label)),
        Expanded(flex: 2, child: Text(value)),
      ],
    ),
  );
  Color colour(String? wrong, ItemTone tone) => wrong == null
      ? look.success
      : switch (tone) {
          ItemTone.warning => look.warning,
          ItemTone.danger => look.danger,
          ItemTone.muted => look.muted,
        };
  Widget open(String name) => TextButton(
    onPressed: () => ShellNotices.maybeOf(context)?.show(name),
    child: const Text('Open'),
  );
  const jobs = [
    (
      name: 'Nightly build of every branch that moved since yesterday',
      wrong: 'Failed: the disk is full',
      tone: ItemTone.danger,
      icon: Icons.error_outline,
      machine: 'Borealis',
      ran: '2 h',
    ),
    (
      name: 'Release signing',
      wrong: 'Waits for your approval',
      tone: ItemTone.warning,
      icon: Icons.pending_outlined,
      machine: 'Cygnus',
      ran: '5 min',
    ),
    (
      name: 'Mirror refresh',
      wrong: 'Stopped on purpose',
      tone: ItemTone.muted,
      icon: Icons.pause_circle_outline,
      machine: 'Draco',
      ran: '3 d',
    ),
    (
      name: 'Backups',
      wrong: null,
      tone: ItemTone.warning,
      icon: Icons.check_circle_outline,
      machine: 'Atlas',
      ran: '1 h',
    ),
  ];
  return ListView(
    padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
    children: [
      for (final job in jobs)
        BriefCard(
          id: job.name,
          // A link to one job asks for it unfolded.
          startsOpen: job.name == 'Release signing',
          brief: ItemBrief(
            name: job.name,
            nameLines: 2,
            sign: Icon(job.icon, size: 18, color: colour(job.wrong, job.tone)),
            wrong: job.wrong,
            tone: job.tone,
            rest: [job.machine],
            end: job.ran,
          ),
          footer: open(job.name),
          menu: ToolMenu(
            icon: Icons.more_vert,
            tooltip: 'Actions for ${job.name}',
            items: () => [
              ShellMenuItem(label: 'Run now', onPressed: () {}),
              ShellMenuItem(label: 'Disable', onPressed: () {}),
            ],
          ),
          // The app's own card, where there is room.
          wide: Card.outlined(
            color: look.raised,
            child: ListTile(
              leading: Icon(job.icon, color: colour(job.wrong, job.tone)),
              title: Text(job.name),
              subtitle: Text(
                [?job.wrong, job.machine, '${job.ran} ago'].join(' · '),
              ),
              trailing: open(job.name),
            ),
          ),
          child: Column(
            children: [
              pair('Machine', job.machine),
              pair('Last run', '${job.ran} ago'),
            ],
          ),
        ),
    ],
  );
}
//<

/// A short word on a row.
class Tag extends StatelessWidget {
  const Tag(this.text, {super.key});

  final String text;

  @override
  Widget build(BuildContext context) {
    final look = LookTokens.of(context);
    return DecoratedBox(
      decoration: BoxDecoration(
        color: look.raised,
        border: Border.all(color: look.border),
        borderRadius: BorderRadius.circular(look.controlRadius),
      ),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
        child: Text(text, style: Theme.of(context).textTheme.bodySmall),
      ),
    );
  }
}

typedef Machine = ({
  String name,
  String system,
  int memory,
  String? wrong,
  String? kind,
  List<String> tags,
});

const machines = <Machine>[
  (
    name: 'Atlas',
    system: 'Linux',
    memory: 64,
    wrong: null,
    kind: null,
    tags: ['builds', 'tests', 'nightly', 'gpu', 'backups', 'mirror', 'cache'],
  ),
  (
    name: 'Borealis',
    system: 'Windows',
    memory: 32,
    wrong: 'Disk almost full',
    kind: null,
    tags: ['desk', 'signing'],
  ),
  (
    name: 'Cygnus',
    system: 'macOS',
    memory: 16,
    wrong: null,
    kind: null,
    tags: ['releases'],
  ),
  (
    name: 'Draco',
    system: 'Linux',
    memory: 128,
    wrong: 'Off since Monday',
    kind: null,
    tags: ['storage', 'backups'],
  ),
  (
    name: 'Eridanus',
    system: 'Linux',
    memory: 8,
    wrong: null,
    kind: 'virtual',
    tags: ['sandbox'],
  ),
  (
    name: 'Fornax',
    system: 'Windows',
    memory: 16,
    wrong: null,
    kind: 'retired',
    tags: [],
  ),
];
//<

//> tree
Widget tree(BuildContext context) => Held(
  () => (chosen: 'Atlas', filter: ''),
  builder: (context, state, set) => SidePane(
    title: 'Hosts',
    aboveDivider: [
      Padding(
        padding: const EdgeInsets.fromLTRB(12, 0, 12, 8),
        child: TextField(
          decoration: const InputDecoration(isDense: true, hintText: 'Find'),
          onChanged: (text) => set((chosen: state.chosen, filter: text)),
        ),
      ),
    ],
    body: ItemTree<Place>(
      label: 'Hosts',
      roots: places,
      children: (place) => place.inside,
      itemId: (place) => place.name,
      name: (place) => place.name,
      startsOpen: (place) => place.isFolder,
      filter: state.filter,
      searched: (place) => '${place.name} ${place.about ?? ''}',
      selected: state.chosen,
      onSelect: (place) => set((chosen: place.name, filter: state.filter)),
      menu: placeMenu,
      row: (context, place) => TreeRow(
        leading: Icon(place.icon),
        subtitle: place.about,
        trailing: [
          if (place.about != null)
            ToolButton(
              icon: Icons.play_arrow,
              tooltip: 'Open ${place.name}',
              onPressed: () {},
            ),
        ],
      ),
    ),
  ),
);

List<ShellMenuItem> placeMenu(Place place) => [
  ShellMenuItem(label: 'Rename ${place.name}', onPressed: () {}),
  ShellMenuItem(label: 'Move to a folder', onPressed: () {}),
];

class Place {
  const Place(this.name, this.icon, {this.about, this.inside = const []});

  final String name;
  final IconData icon;
  final String? about;
  final List<Place> inside;

  bool get isFolder => icon == Icons.folder_outlined;
}

const places = [
  Place(
    'Observatory',
    Icons.folder_outlined,
    inside: [
      Place(
        'Atlas',
        Icons.dns_outlined,
        inside: [
          Place('Desktop', Icons.monitor, about: 'RDP'),
          Place('Shell', Icons.terminal, about: 'SSH'),
        ],
      ),
      Place('Borealis', Icons.dns_outlined, about: '10.0.0.12'),
    ],
  ),
  Place(
    'Workshop',
    Icons.folder_outlined,
    inside: [Place('Cygnus', Icons.dns_outlined, about: '10.0.1.4')],
  ),
  Place('Draco', Icons.dns_outlined, about: '10.0.2.9'),
];
//<

//> tree_files
Widget treeFiles(BuildContext context) => ItemTree<String>(
  label: 'Files',
  roots: const ['/home', '/media', '/root'],
  children: (path) => path.contains('.') ? const [] : null,
  load: listFolder,
  itemId: (path) => path,
  name: (path) => path.split('/').last,
  startsOpen: (path) => path.lastIndexOf('/') == 0,
  drag: (path) => path.contains('.') ? path : null,
  row: (context, path) => TreeRow(
    leading: Icon(
      path.contains('.') ? Icons.description_outlined : Icons.folder_outlined,
    ),
  ),
);

/// What a host answers after a while.
Future<List<String>> listFolder(String path) async {
  await Future<void>.delayed(const Duration(milliseconds: 600));
  return switch (path) {
    '/home' => ['/home/plans', '/home/notes.md', '/home/sky.png'],
    '/home/plans' => ['/home/plans/night.yaml'],
    '/media' => const [],
    _ => throw const FileRefused('permission denied'),
  };
}

class FileRefused implements Exception {
  const FileRefused(this.why);

  final String why;

  @override
  String toString() => why;
}
//<

//> tree_viewer
Widget treeViewer(BuildContext context) => Held(
  () => Json('', '', jsonDecode(document())).inside,
  builder: (context, roots, _) {
    final look = LookTokens.of(context);
    return ItemTree<Json>(
      label: 'stars.json',
      roots: roots,
      children: (node) => node.inside,
      itemId: (node) => node.path,
      name: (node) => '${node.key}: ${node.text}',
      startsOpen: (_) => true,
      row: (context, node) => TreeRow(
        title: Text.rich(
          TextSpan(
            style: const TextStyle(fontFamily: 'monospace', fontSize: 12),
            children: [
              TextSpan(
                text: '${node.key}: ',
                style: TextStyle(color: look.accent),
              ),
              TextSpan(
                text: node.text,
                style: TextStyle(
                  color: switch (node.value) {
                    String() => look.success,
                    num() => look.warning,
                    bool() => look.danger,
                    _ => look.muted,
                  },
                ),
              ),
            ],
          ),
          maxLines: 6,
        ),
      ),
    );
  },
);

/// A value of a JSON document, and where it is.
class Json {
  Json(this.path, this.key, this.value);

  final String path, key;
  final Object? value;

  late final List<Json> inside = switch (value) {
    final Map<String, Object?> map => [
      for (final MapEntry(:key, :value) in map.entries)
        Json('$path/$key', key, value),
    ],
    final List<Object?> list => [
      for (final (at, value) in list.indexed) Json('$path/$at', '$at', value),
    ],
    _ => const [],
  };

  String get text => switch (value) {
    final Map<String, Object?> map => '{${map.length}}',
    final List<Object?> list => '[${list.length}]',
    final value => jsonEncode(value),
  };
}

/// A document of 50,000 rows.
String document() => jsonEncode({
  'epoch': 'J2000',
  'stars': [
    for (var i = 1; i <= 10000; i++)
      {
        'name': 'HD $i',
        'magnitude': i % 90 / 10,
        'variable': i % 7 == 0,
        'note': i % 3 == 1
            ? 'Measured on four nights through a hydrogen alpha filter, with '
                  'the dome half open and wind from the north; the third of '
                  'them is left out of the mean, for the guiding was lost.'
            : null,
      },
  ],
});
//<

//> list_detail
Widget listDetail(BuildContext context) => Held<String?>(
  () => 'Atlas',
  builder: (context, shown, show) => ListDetail(
    onClose: () => show(null),
    list: ListView(
      children: [
        for (final host in hosts)
          SideRow(
            leading: const Icon(Icons.dns_outlined),
            title: host.name,
            subtitle: host.system,
            selected: host.name == shown,
            onTap: () => show(host.name),
          ),
      ],
    ),
    empty: const EmptyState(icon: Icons.dns_outlined, title: 'Choose a host'),
    detailLabel: shown,
    detail: shown == null
        ? null
        : Padding(
            key: ValueKey(shown),
            padding: const EdgeInsets.all(16),
            child: Builder(
              builder: (context) => Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                spacing: 8,
                children: [
                  if (!ListDetail.isBeside(context))
                    ToolButton(
                      icon: Icons.arrow_back,
                      tooltip: 'Back to the hosts',
                      onPressed: () => show(null),
                    ),
                  Text(shown, style: Theme.of(context).textTheme.titleLarge),
                ],
              ),
            ),
          ),
  ),
);
//<

//> empty
Widget empty(BuildContext context) => Row(
  children: [
    const Expanded(
      child: EmptyState(
        icon: Icons.photo_library_outlined,
        title: 'No pictures yet',
        body: 'Drop some here, or choose them.',
      ),
    ),
    Expanded(
      child: EmptyState(
        icon: Icons.cloud_off_outlined,
        title: 'The pictures could not be read',
        body: 'The server does not answer.',
        problem: true,
        actions: [
          OutlinedButton(onPressed: () {}, child: const Text('Try again')),
        ],
      ),
    ),
  ],
);

//<
