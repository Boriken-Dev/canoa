import 'package:caney/caney.dart';
import 'package:material_ui/material_ui.dart';

/// What the frames of the gallery are filled with.
class SampleBar extends StatelessWidget {
  const SampleBar(this.title, {super.key});

  final String title;

  @override
  Widget build(BuildContext context) => Material(
    color: ShellLook.of(context).bar,
    child: Padding(
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 4),
      child: Row(
        children: [
          if (ShellFrame.of(context).hasNavigation)
            ToolButton(
              icon: Icons.menu,
              tooltip: 'Sections',
              onPressed: ShellFrame.of(context).openNavigation,
            ),
          const SizedBox(width: 4),
          Expanded(
            child: Text(title, style: Theme.of(context).textTheme.titleSmall),
          ),
          ToolButton(
            icon: Icons.search,
            tooltip: 'Find',
            onPressed: () => showCommandPalette(
              context,
              items: [
                CommandItem(
                  label: 'Start a run',
                  icon: Icons.play_arrow,
                  run: () {},
                ),
              ],
            ),
          ),
        ],
      ),
    ),
  );
}

class SampleStatus extends StatelessWidget {
  const SampleStatus(this.text, {super.key});

  final String text;

  @override
  Widget build(BuildContext context) => Material(
    color: ShellLook.of(context).bar,
    child: Padding(
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 4),
      child: Row(
        spacing: 6,
        children: [
          Icon(Icons.circle, size: 8, color: LookTokens.of(context).success),
          Expanded(
            child: Text(text, style: Theme.of(context).textTheme.labelSmall),
          ),
        ],
      ),
    ),
  );
}

class SampleSide extends StatefulWidget {
  const SampleSide({super.key});

  @override
  State<SampleSide> createState() => _SampleSideState();
}

class _SampleSideState extends State<SampleSide> {
  String _chosen = 'Night survey';

  @override
  Widget build(BuildContext context) => SidePane(
    title: 'Plans',
    trailing: ToolButton(
      icon: Icons.add,
      tooltip: 'New plan',
      onPressed: () {},
    ),
    body: ListView(
      children: [
        for (final (name, about) in const [
          ('Night survey', 'Running, 42 minutes'),
          ('Calibration', 'Today, 18:20'),
          ('Mirror test', 'Yesterday'),
          ('Dark frames', '3 December'),
        ])
          SideRow(
            leading: const Icon(Icons.description_outlined),
            title: name,
            subtitle: about,
            selected: name == _chosen,
            onTap: () => setState(() => _chosen = name),
          ),
      ],
    ),
  );
}

class SampleRuns extends StatelessWidget {
  const SampleRuns({super.key});

  @override
  Widget build(
    BuildContext context,
  ) => ItemTable<(String, String, String, String)>(
    rows: const [
      ('M 31', 'Done', '120 s', '18:42'),
      ('M 42', 'Done', '60 s', '18:51'),
      ('NGC 7000', 'Running', '300 s', '19:04'),
      ('IC 1396', 'Waiting', '300 s', ''),
      ('M 45', 'Waiting', '90 s', ''),
    ],
    rowId: (row) => row.$1,
    current: 'NGC 7000',
    cardsBelow: 0,
    onOpen: (_) {},
    columns: [
      ItemColumn(id: 'name', label: 'Target', cell: (_, row) => Text(row.$1)),
      ItemColumn(id: 'state', label: 'State', cell: (_, row) => Text(row.$2)),
      ItemColumn(
        id: 'time',
        label: 'Exposure',
        atEnd: true,
        width: 100,
        leaves: 2,
        cell: (_, row) => Text(row.$3),
      ),
      ItemColumn(
        id: 'at',
        label: 'Began',
        atEnd: true,
        width: 90,
        leaves: 1,
        cell: (_, row) => row.$4.isEmpty ? null : Text(row.$4),
      ),
    ],
  );
}

class SampleFacts extends StatelessWidget {
  const SampleFacts({super.key});

  @override
  Widget build(BuildContext context) => ListView(
    padding: const EdgeInsets.all(12),
    children: [
      for (final (what, value) in const [
        ('Target', 'NGC 7000'),
        ('Filter', 'Hydrogen alpha'),
        ('Exposure', '300 s'),
        ('Frames', '14 of 40'),
      ]) ...[
        Text(
          what,
          style: Theme.of(context).textTheme.labelSmall
              ?.copyWith(color: LookTokens.of(context).muted),
        ),
        Text(value),
        const SizedBox(height: 12),
      ],
    ],
  );
}

class SampleLog extends StatelessWidget {
  const SampleLog({super.key});

  @override
  Widget build(BuildContext context) => ListView(
    padding: const EdgeInsets.all(12),
    children: [
      for (final line in const [
        '19:04:11  dome open',
        '19:04:12  filter: hydrogen alpha',
        '19:04:20  guiding on HD 199629',
        '19:09:21  frame 14 written, 32 MB',
      ])
        Text(
          line,
          style: const TextStyle(
            fontFamily: 'monospace',
            fontSize: 12,
            height: 1.5,
          ),
        ),
    ],
  );
}
