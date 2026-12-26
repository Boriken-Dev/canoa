import 'package:caney/caney.dart';
import 'package:material_ui/material_ui.dart';

import '../entry.dart';

const inputEntries = [
  GalleryEntry(
    'tabs',
    'Tabs',
    widgets: {'TabStrip'},
    builder: tabs,
    size: Size(720, 180),
    padded: false,
  ),
  GalleryEntry(
    'tools',
    'Tool buttons',
    widgets: {'ToolButton', 'ToolMenu'},
    builder: tools,
    size: Size(420, 90),
  ),
  GalleryEntry(
    'menu_area',
    'Menu by the right button',
    widgets: {'MenuArea', 'SideRow'},
    builder: menuArea,
    size: Size(420, 180),
  ),
  GalleryEntry(
    'segments',
    'Choice out of a few',
    widgets: {'SegmentedChoice'},
    builder: segments,
    size: Size(480, 200),
  ),
  GalleryEntry(
    'settings',
    'Settings',
    widgets: {'SettingsGroup', 'SettingsRow', 'SettingsSwitch'},
    builder: settings,
    size: Size(720, 460),
  ),
  GalleryEntry(
    'shortcuts',
    'Shortcuts',
    widgets: {'ShortcutSettings'},
    builder: shortcuts,
    size: Size(640, 280),
  ),
  GalleryEntry(
    'palette',
    'Command palette',
    widgets: {'CommandPalette'},
    builder: palette,
    size: Size(640, 460),
  ),
  GalleryEntry(
    'command_line',
    'Command to copy',
    widgets: {'CommandLine'},
    builder: commandLine,
    size: Size(560, 120),
  ),
  GalleryEntry(
    'link',
    'Link',
    widgets: {'AppLink'},
    builder: link,
    size: Size(480, 110),
  ),
  GalleryEntry(
    'qr',
    'QR code',
    widgets: {'QrPicture'},
    builder: qr,
    size: Size(320, 300),
  ),
];

//> tabs
Widget tabs(BuildContext context) => Held(
  () => (shown: 'notes', all: _open),
  builder: (context, state, set) => Column(
    children: [
      TabStrip(
        label: 'Open',
        tabs: state.all,
        selected: state.shown,
        onSelect: (id) => set((shown: id, all: state.all)),
        onClose: (id) {
          final rest = state.all.where((tab) => tab.id != id).toList();
          if (rest.isEmpty) return;
          final shown = id == state.shown ? rest.first.id : state.shown;
          set((shown: shown, all: rest));
        },
        onMove: (id, index) {
          final tab = state.all.firstWhere((tab) => tab.id == id);
          final moved = [...state.all]
            ..remove(tab)
            ..insert(index, tab);
          set((shown: state.shown, all: moved));
        },
        onAdd: () => ShellNotices.maybeOf(context)?.show('A new tab'),
      ),
      Expanded(child: Center(child: Text('What "${state.shown}" shows'))),
    ],
  ),
);

const _open = [
  ShellTab(id: 'main', label: 'main.dart', icon: Icons.code),
  ShellTab(id: 'notes', label: 'Notes', icon: Icons.notes),
  ShellTab(
    id: 'build',
    label: 'Build',
    icon: Icons.terminal,
    mark: TabMark(label: 'Failed', color: Color(0xFFD64545), urgency: 1),
  ),
  ShellTab(
    id: 'chat',
    label: 'Messages',
    icon: Icons.chat_bubble_outline,
    badge: 4,
  ),
];
//<

//> tools
Widget tools(BuildContext context) => Held(
  () => true,
  builder: (context, wraps, wrap) => Row(
    spacing: 2,
    children: [
      ToolButton(icon: Icons.undo, tooltip: 'Undo', onPressed: () {}),
      const ToolButton(icon: Icons.redo, tooltip: 'Redo', onPressed: null),
      ToolButton(
        icon: Icons.wrap_text,
        tooltip: 'Wrap the lines',
        keys: 'Alt+Z',
        selected: wraps,
        onPressed: () => wrap(!wraps),
      ),
      ToolMenu(
        icon: Icons.more_horiz,
        tooltip: 'More',
        items: () => [
          ShellMenuItem(
            label: 'Copy',
            icon: Icons.copy,
            keys: 'Ctrl+C',
            onPressed: () {},
          ),
          const ShellMenuItem(label: 'Paste', onPressed: null),
          const ShellMenuItem.divider(),
          ShellMenuItem(
            label: 'Wrap the lines',
            checked: wraps,
            onPressed: () => wrap(!wraps),
          ),
        ],
      ),
    ],
  ),
);
//<

//> menu_area
Widget menuArea(BuildContext context) {
  // One list for the right button, a held finger, the menu key and the row's button.
  List<ShellMenuItem> menuOf(String host) => [
    ShellMenuItem(label: 'Open $host aside', onPressed: () {}),
    const ShellMenuItem.divider(),
    ShellMenuItem(label: 'Restart', icon: Icons.refresh, onPressed: () {}),
  ];
  return ListView(
    shrinkWrap: true,
    children: [
      for (final host in const ['Atlas', 'Borealis', 'Cygnus'])
        MenuArea(
          items: () => menuOf(host),
          child: SideRow(
            title: host,
            onTap: () {},
            trailing: [
              ToolMenu(
                icon: Icons.more_horiz,
                tooltip: 'More for $host',
                items: () => menuOf(host),
              ),
            ],
          ),
        ),
    ],
  );
}
//<

//> segments
Widget segments(BuildContext context) => Held(
  () => 'day',
  builder: (context, chosen, choose) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    spacing: 16,
    children: [
      // In a page, in a row of tools, and as a menu where there is no room.
      for (final (width, compact) in const [
        (400.0, false),
        (400.0, true),
        (120.0, true),
      ])
        SizedBox(
          width: width,
          child: SegmentedChoice(
            label: 'Time',
            compact: compact,
            options: const [
              SegmentOption(value: 'day', label: 'Day'),
              SegmentOption(value: 'week', label: 'Week'),
              SegmentOption(value: 'month', label: 'Month'),
              SegmentOption(value: 'year', label: 'Year', enabled: false),
            ],
            selected: chosen,
            onChanged: choose,
          ),
        ),
    ],
  ),
);
//<

//> settings
Widget settings(BuildContext context) => Held(
  () => (theme: 'system', updates: true, early: false),
  builder: (context, value, set) => ListView(
    children: [
      SettingsGroup(
        title: 'Look',
        children: [
          SettingsRow(
            title: 'Theme',
            description: 'System follows the computer.',
            controlSaysTitle: true,
            control: SegmentedChoice(
              label: 'Theme',
              compact: true,
              options: const [
                SegmentOption(value: 'system', label: 'System'),
                SegmentOption(value: 'light', label: 'Light'),
                SegmentOption(value: 'dark', label: 'Dark'),
              ],
              selected: value.theme,
              onChanged: (to) =>
                  set((theme: to, updates: value.updates, early: value.early)),
            ),
          ),
        ],
      ),
      const SizedBox(height: 24),
      SettingsGroup(
        title: 'Updates',
        description: 'Fetched while the app is idle.',
        children: [
          SettingsSwitch(
            title: 'Install updates',
            description: 'At the next start.',
            value: value.updates,
            onChanged: (to) =>
                set((theme: value.theme, updates: to, early: value.early)),
          ),
          SettingsSwitch(
            title: 'Try versions early',
            indented: true,
            value: value.early,
            onChanged: value.updates
                ? (to) => set((theme: value.theme, updates: true, early: to))
                : null,
          ),
          SettingsRow(
            title: 'Server',
            note: const Text('Set by your organisation'),
            description: 'updates.example.org',
            controlEnabled: false,
            control: TextButton(onPressed: () {}, child: const Text('Change')),
          ),
        ],
      ),
    ],
  ),
);
//<

//> shortcuts
Widget shortcuts(BuildContext context) => Held(
  () => const {'save': 'Ctrl+Shift+S'},
  builder: (context, own, set) => SingleChildScrollView(
    child: ShortcutSettings(
      title: 'Shortcuts',
      table: ShortcutTable(const [
        ShortcutSpec(id: 'find', what: 'Find a command', keys: 'Mod+K'),
        ShortcutSpec(id: 'save', what: 'Save', keys: 'Mod+S'),
        ShortcutSpec(id: 'rail', what: 'Fold the sections', keys: 'Mod+B'),
      ], overrides: own),
      onChanged: set,
    ),
  ),
);
//<

//> palette
Widget palette(BuildContext context) => Align(
  alignment: Alignment.topCenter,
  // showCommandPalette(context, items: ...) opens it over the window.
  child: CommandPalette(
    items: [
      for (final (group, icon, label, detail) in const [
        ('Sections', Icons.play_circle_outline, 'Go to the runs', null),
        ('Sections', Icons.inventory_2_outlined, 'Go to the archive', null),
        ('Runs', Icons.notes, 'Night survey', 'Running, 42 minutes'),
        ('Runs', Icons.notes, 'Mirror test', 'Yesterday'),
        ('Settings', Icons.dark_mode_outlined, 'Use the dark theme', null),
      ])
        CommandItem(
          label: label,
          detail: detail,
          icon: icon,
          group: group,
          run: () => ShellNotices.maybeOf(context)?.show(label),
        ),
    ],
  ),
);
//<

//> command_line
Widget commandLine(BuildContext context) => const Align(
  alignment: AlignmentDirectional.topStart,
  child: CommandLine('ssh -L 8080:localhost:80 dome.example.org'),
);
//<

//> link
Widget link(BuildContext context) => Align(
  alignment: AlignmentDirectional.topStart,
  child: AppLink(
    onOpen: () => ShellNotices.maybeOf(context)?.show('Opened here'),
    address: Uri.parse('https://example.org/runs/42'),
    borderRadius: BorderRadius.circular(8),
    child: const Padding(
      padding: EdgeInsets.all(12),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        spacing: 12,
        children: [
          Icon(Icons.description_outlined),
          Flexible(child: Text('Night survey (Ctrl opens it in a new tab)')),
        ],
      ),
    ),
  ),
);
//<

//> qr
Widget qr(BuildContext context) => const Center(
  child: QrPicture('https://example.org/pair', label: 'The address to pair'),
);

//<
