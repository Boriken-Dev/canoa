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
      selectableText: true,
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
