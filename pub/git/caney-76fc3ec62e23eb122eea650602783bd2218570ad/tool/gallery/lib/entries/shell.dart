import 'package:caney/caney.dart';
import 'package:material_ui/material_ui.dart';

import '../entry.dart';
import '../sample.dart';

const shellEntries = [
  GalleryEntry(
    'frame',
    'Frame',
    widgets: {'ShellFrame', 'SidePane', 'SideRow'},
    builder: frame,
    size: Size(1280, 800),
    padded: false,
  ),
  GalleryEntry(
    'panels',
    'Panels',
    widgets: {'ShellFrame', 'LayoutControls', 'TabStrip'},
    builder: panels,
    size: Size(1100, 700),
    padded: false,
  ),
  GalleryEntry(
    'rail',
    'Section rail',
    widgets: {'SectionRail'},
    builder: rail,
    size: Size(560, 480),
  ),
  GalleryEntry(
    'side_pane',
    'Side pane',
    widgets: {'SidePane', 'SideRow'},
    builder: sidePane,
    size: Size(360, 480),
    padded: false,
  ),
  GalleryEntry(
    'split',
    'Split',
    widgets: {'SplitPane', 'ResizeDivider'},
    builder: split,
    size: Size(720, 360),
    padded: false,
  ),
  GalleryEntry(
    'edge_bar',
    'Bar that hides',
    widgets: {'EdgeBar'},
    builder: edgeBar,
    size: Size(640, 360),
    padded: false,
  ),
  GalleryEntry(
    'picture_frame',
    'Picture that fills the window',
    widgets: {'PictureFrame'},
    builder: pictureFrame,
    size: Size(640, 360),
    padded: false,
  ),
  GalleryEntry(
    'kept_alive',
    'Kept alive',
    widgets: {'KeptAlive'},
    builder: keptAlive,
    size: Size(480, 200),
  ),
  GalleryEntry(
    'escape_leaves',
    'Page that Escape leaves',
    widgets: {'EscapeLeaves'},
    builder: escapeLeaves,
    size: Size(480, 240),
    padded: false,
  ),
  GalleryEntry(
    'back_handler',
    'A screen\'s own Back',
    widgets: {'BackHandler'},
    builder: backHandler,
    size: Size(480, 200),
  ),
  GalleryEntry(
    'reach',
    'Across the room',
    widgets: {'ShellReachScope'},
    builder: reach,
    size: Size(960, 540),
    padded: false,
  ),
  GalleryEntry(
    'first_focus',
    'Where a remote begins',
    widgets: {'FirstFocus'},
    builder: firstFocus,
    size: Size(560, 200),
  ),
  GalleryEntry(
    'words',
    'Words of the app',
    widgets: {'ShellWordsScope'},
    builder: words,
    size: Size(560, 120),
  ),
  GalleryEntry(
    'later',
    'A part loaded later',
    widgets: {'DeferredView'},
    builder: later,
    size: Size(560, 160),
  ),
  GalleryEntry(
    'search',
    'A search field',
    widgets: {'SearchField'},
    builder: search,
    size: Size(480, 280),
  ),
];

//> frame
Widget frame(BuildContext context) => Held(
  () => ShellLayout()..setPanelOpen(PanelSlot.right, true),
  builder: (context, layout, _) => ShellFrame(
    layout: layout,
    breakpoints: const ShellBreakpoints(panelBeside: 900),
    sideWidth: 248,
    topBar: const SampleBar('Observatory'),
    sections: [
      AppSection(
        id: 'runs',
        label: 'Runs',
        icon: Icons.play_circle_outline,
        badge: ValueNotifier(3),
        side: (_) => const SampleSide(),
        main: (_) => const SampleRuns(),
      ),
      AppSection(
        id: 'instruments',
        label: 'Instruments',
        icon: Icons.sensors,
        main: (_) => const EmptyState(title: 'No instruments'),
      ),
      AppSection(
        id: 'archive',
        label: 'Archive',
        icon: Icons.inventory_2_outlined,
        main: (_) => const EmptyState(title: 'The archive is empty'),
      ),
      AppSection(
        id: 'settings',
        label: 'Settings',
        icon: Icons.settings_outlined,
        atFoot: true,
        main: (_) => const EmptyState(title: 'Settings'),
      ),
    ],
    right: ShellPanel(
      title: 'Details',
      size: 280,
      body: (_) => const SampleFacts(),
    ),
    statusBar: const SampleStatus('Connected to the dome, 4 °C'),
  ),
);
//<

//> panels
Widget panels(BuildContext context) => Held(
  () => ShellLayout()
    ..setPanelOpen(PanelSlot.right, true)
    ..setPanelOpen(PanelSlot.bottom, true),
  builder: (context, layout, _) => ShellFrame(
    layout: layout,
    breakpoints: const ShellBreakpoints(panelBeside: 900),
    sections: [
      AppSection(
        id: 'runs',
        label: 'Runs',
        icon: Icons.play_circle_outline,
        main: (_) => const SampleRuns(),
      ),
    ],
    right: ShellPanel(
      title: 'Details',
      size: 300,
      menu: () => [
        ShellMenuItem(label: 'Copy all', icon: Icons.copy, onPressed: () {}),
      ],
      body: (_) => const SampleFacts(),
    ),
    bottom: ShellPanel(
      title: 'Output',
      size: 220,
      underMain: true,
      // Tabs in place of the title, with the panel's own buttons at their end.
      header: (context, controls) => Held(
        () => 'log',
        builder: (_, shown, show) => TabStrip(
          label: 'Output',
          tabs: const [
            ShellTab(id: 'log', label: 'Log', closable: false),
            ShellTab(
              id: 'problems',
              label: 'Problems',
              badge: 2,
              closable: false,
            ),
          ],
          selected: shown,
          onSelect: show,
          trailing: [controls],
        ),
      ),
      body: (_) => const SampleLog(),
    ),
  ),
);
//<

//> rail
Widget rail(BuildContext context) => Held(
  () => 'mail',
  builder: (context, chosen, choose) => Row(
    spacing: 32,
    children: [
      // Labels, names under the icons, icons alone.
      for (final (labelled, named) in [
        (true, false),
        (false, true),
        (false, false),
      ])
        Flexible(
          flex: labelled ? 3 : 1,
          child: SectionRail(
            sections: _places,
            selected: chosen,
            onSelect: choose,
            labelled: labelled,
            named: named,
          ),
        ),
    ],
  ),
);

const _work = SectionGroup(id: 'work', label: 'Work');
const _home = SectionGroup(id: 'home', label: 'Home');

final _places = [
  for (final (id, label, icon, group) in const [
    ('mail', 'Mail', Icons.mail_outline, _work),
    ('board', 'Board', Icons.dashboard_outlined, _work),
    ('photos', 'Photos', Icons.photo_outlined, _home),
    ('settings', 'Settings', Icons.settings_outlined, null),
  ])
    AppSection(
      id: id,
      label: label,
      icon: icon,
      group: group,
      atFoot: group == null,
      badge: id == 'mail' ? ValueNotifier(12) : null,
      main: (_) => const SizedBox(),
    ),
];
//<

//> side_pane
Widget sidePane(BuildContext context) => Held(
  () => 'b',
  builder: (context, chosen, choose) => SidePane(
    title: 'Hosts',
    trailing: ToolMenu(
      icon: Icons.more_horiz,
      tooltip: 'More',
      items: () => [ShellMenuItem(label: 'Add a host', onPressed: () {})],
    ),
    aboveDivider: const [
      Padding(
        padding: EdgeInsets.fromLTRB(16, 0, 16, 12),
        child: TextField(
          decoration: InputDecoration(
            hintText: 'Narrow the list',
            isDense: true,
            border: OutlineInputBorder(),
          ),
        ),
      ),
    ],
    body: ListView(
      children: [
        for (final (id, name, about) in const [
          ('a', 'Atlas', 'Linux, on for 12 days'),
          ('b', 'Borealis', 'Windows, on for 3 hours'),
          ('c', 'A name much longer than the pane is wide', 'Asleep'),
        ])
          SideRow(
            leading: const Icon(Icons.dns_outlined),
            title: name,
            subtitle: about,
            selected: id == chosen,
            onTap: () => choose(id),
          ),
      ],
    ),
    footer: const Padding(
      padding: EdgeInsets.all(12),
      child: Text('3 hosts, 1 asleep'),
    ),
  ),
);
//<

//> split
Widget split(BuildContext context) => const SplitPane(
  size: 220,
  first: Center(child: Text('Drag the bar')),
  second: SplitPane(
    axis: Axis.vertical,
    sized: SplitPart.second,
    size: 120,
    minSize: 60,
    first: Center(child: Text('Main')),
    second: Center(child: Text('Below')),
  ),
);
//<

//> edge_bar
Widget edgeBar(BuildContext context) => Held(
  () => false,
  builder: (context, hides, hide) => EdgeBar(
    hides: hides,
    bar: Material(
      color: ShellLook.of(context).bar,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 4),
        child: Row(
          children: [
            const Expanded(child: Text('Borealis')),
            ToolButton(
              icon: hides ? Icons.push_pin_outlined : Icons.push_pin,
              tooltip: hides ? 'Keep the bar' : 'Hide the bar',
              onPressed: () => hide(!hides),
            ),
          ],
        ),
      ),
    ),
    child: ColoredBox(
      color: LookTokens.of(context).raised,
      child: const Center(child: Text('The screen of another computer')),
    ),
  ),
);
//<

//> kept_alive
Widget keptAlive(BuildContext context) => Held(
  () => true,
  builder: (context, shown, show) => Column(
    children: [
      SettingsSwitch(
        title: 'Show the field',
        description: 'Its text is there when it comes back.',
        value: shown,
        onChanged: show,
      ),
      Expanded(
        child: KeptAlive(
          shown: shown,
          child: const Align(
            alignment: Alignment.topCenter,
            child: TextField(
              decoration: InputDecoration(hintText: 'Write something'),
            ),
          ),
        ),
      ),
    ],
  ),
);
//<

//> escape_leaves
Widget escapeLeaves(BuildContext context) => Navigator(
  onGenerateInitialRoutes: (_, _) => [
    MaterialPageRoute<void>(builder: (_) => const RunsPage()),
    MaterialPageRoute<void>(builder: (_) => const RunPage()),
  ],
);

class RunsPage extends StatelessWidget {
  const RunsPage({super.key});

  @override
  Widget build(BuildContext context) => Scaffold(
    body: Center(
      child: FilledButton(
        autofocus: true,
        onPressed: () =>
            Navigator.of(context)
                .push(MaterialPageRoute<void>(builder: (_) => const RunPage())),
        child: const Text('Open the run'),
      ),
    ),
  );
}

class RunPage extends StatelessWidget {
  const RunPage({super.key});

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: const Text('Run 128')),
    body: const EscapeLeaves(
      child: Center(child: Text('Escape goes back, as the arrow does.')),
    ),
  );
}

//<

//> back_handler
/// Android's Back, a remote's and Escape where it stands for Back go from the run to the list, as the button does. A
/// browser's Back goes by the address.
Widget backHandler(BuildContext context) => Held<bool>(
  () => false,
  builder: (context, opened, open) => BackHandler(
    onBack: opened ? () => open(false) : null,
    child: Center(
      child: opened
          ? TextButton(
              onPressed: () => open(false),
              child: const Text('Run 128: back to the list'),
            )
          : FilledButton(
              onPressed: () => open(true),
              child: const Text('Open run 128'),
            ),
    ),
  ),
);
//<

//> reach
Widget reach(BuildContext context) => const ShellReachScope(
  reach: ShellReach.television(),
  child: SafeArea(child: SampleRuns()),
);
//<

//> first_focus
/// With a remote: a question takes another content's place, and its first button has the focus, so OK answers it.
Widget firstFocus(BuildContext context) => ShellReachScope(
  reach: const ShellReach(steering: Steering.arrows),
  child: Held(
    () => false,
    builder: (context, asking, ask) => FirstFocus(
      child: Center(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: asking
              ? [
                  const Text('The link is lost. Try again?'),
                  TextButton(
                    onPressed: () => ask(false),
                    child: const Text('Try again'),
                  ),
                ]
              : [
                  TextButton(
                    onPressed: () => ask(true),
                    child: const Text('Lose the link'),
                  ),
                ],
        ),
      ),
    ),
  ),
);
//<

//> words
Widget words(BuildContext context) => const ShellWordsScope(
  words: SpanishWords(),
  child: CommandLine('caney create mi_app'),
);

class SpanishWords extends ShellWords {
  const SpanishWords();

  @override
  String get copyCommand => 'Copiar la orden';

  @override
  String get copied => 'Copiada';
}

//<

//> picture_frame
/// A made-up film. While it plays the controls go by themselves; a tap or the mouse brings them back.
Widget pictureFrame(BuildContext context) => Held(
  () => (layers: PictureLayers(), playing: ValueNotifier(true)),
  builder: (context, film, _) => PictureFrame(
    layers: film.layers,
    mayHide: film.playing,
    picture: const DecoratedBox(
      decoration: BoxDecoration(
        gradient: LinearGradient(
          begin: Alignment.topCenter,
          end: Alignment.bottomCenter,
          colors: [Color(0xFF16213E), Color(0xFF8A4F7D), Color(0xFFF2A65A)],
        ),
      ),
      child: SizedBox.expand(),
    ),
    top: const ListTile(title: Text("The Lighthouse Keeper's Goat")),
    bottom: Row(
      children: [
        ValueListenableBuilder(
          valueListenable: film.playing,
          builder: (context, playing, _) => IconButton(
            tooltip: playing ? 'Pause' : 'Play',
            icon: Icon(playing ? Icons.pause : Icons.play_arrow),
            onPressed: () => film.playing.value = !playing,
          ),
        ),
        const Spacer(),
        TextButton(
          onPressed: () => film.layers.open('chapters'),
          child: const Text('Chapters'),
        ),
      ],
    ),
    lists: {
      'chapters': PictureList(
        edge: PictureEdge.end,
        builder: (context) => Column(
          children: [
            for (final chapter in ['The ferry', 'Low tide', 'The lamp'])
              ListTile(title: Text(chapter), onTap: film.layers.close),
          ],
        ),
      ),
    },
  ),
);
//<

//> later
Widget later(BuildContext context) => Held(
  // In an app, one for each part: DeferredPart(reports.loadLibrary).
  () => DeferredPart(() => Future<void>.delayed(const Duration(seconds: 2))),
  builder: (context, part, _) => DeferredView(
    part: part,
    builder: (context) => const Center(child: Text('The reports are here.')),
  ),
);
//<

//> search
Widget search(BuildContext context) => Held(
  () => '',
  builder: (context, query, set) => Column(
    children: [
      SearchField(hint: 'Find a star', onChanged: set),
      Expanded(
        child: ListView(
          children: [
            for (final name in const ['Vega', 'Deneb', 'Altair', 'Sirius'])
              if (name.toLowerCase().contains(query.toLowerCase()))
                ListTile(title: Text(name)),
          ],
        ),
      ),
    ],
  ),
);
//<
