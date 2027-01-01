import 'package:caney/caney.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'entries/appearance.dart';
import 'entries/elsewhere.dart';
import 'entries/input.dart';
import 'entries/lists.dart';
import 'entries/markdown.dart';
import 'entries/messages.dart';
import 'entries/pictures.dart';
import 'entries/plots.dart';
import 'entries/shell.dart';
import 'entries/sign_in.dart';
import 'entries/terminal.dart';
import 'entries/viewers.dart';
import 'entries/windows.dart';
import 'entry.dart';

/// Every widget of caney. The id of a group is the name of its file in `entries/`.
const List<GalleryGroup> galleryGroups = [
  (id: 'shell', label: 'Shell', icon: Icons.web_asset, entries: shellEntries),
  (
    id: 'lists',
    label: 'Lists',
    icon: Icons.table_rows_outlined,
    entries: listEntries,
  ),
  (id: 'input', label: 'Input', icon: Icons.tune, entries: inputEntries),
  (
    id: 'messages',
    label: 'Messages',
    icon: Icons.chat_bubble_outline,
    entries: messageEntries,
  ),
  (
    id: 'appearance',
    label: 'Looks',
    icon: Icons.palette_outlined,
    entries: appearanceEntries,
  ),
  (
    id: 'markdown',
    label: 'Markdown',
    icon: Icons.article_outlined,
    entries: markdownEntries,
  ),
  (
    id: 'viewers',
    label: 'Files',
    icon: Icons.description_outlined,
    entries: viewerEntries,
  ),
  (
    id: 'pictures',
    label: 'Pictures',
    icon: Icons.image_outlined,
    entries: pictureEntries,
  ),
  (
    id: 'elsewhere',
    label: 'Elsewhere',
    icon: Icons.connected_tv_outlined,
    entries: elsewhereEntries,
  ),
  (id: 'plots', label: 'Plots', icon: Icons.show_chart, entries: plotEntries),
  (
    id: 'terminal',
    label: 'Terminal',
    icon: Icons.terminal,
    entries: terminalEntries,
  ),
  (
    id: 'sign_in',
    label: 'Sign in',
    icon: Icons.lock_outline,
    entries: signInEntries,
  ),
  (
    id: 'windows',
    label: 'Windows',
    icon: Icons.open_in_new,
    entries: windowEntries,
  ),
];

/// The gallery's own window: the groups as sections, the entries of one beside it, and under it the code.
class Gallery extends StatefulWidget {
  const Gallery({super.key, this.code, this.look = const StageLook()});

  /// How it is drawn at first.
  final StageLook look;

  /// Gives the text of a group's file; from the app's assets when null.
  final Future<String> Function(String group)? code;

  @override
  State<Gallery> createState() => _GalleryState();
}

class _GalleryState extends State<Gallery> {
  final _layout = ShellLayout()..setPanelOpen(PanelSlot.bottom, true);
  late final _look = ValueNotifier(widget.look);
  late final _routes = ShellRoutes(home: _home);
  // The gallery's own: its mode is what the page is painted in first, and not that of an example in it.
  late final _appearance = Appearance(
    looks: [BasicLooks.neutral],
    choice: AppearanceChoice(mode: widget.look.dark ? 'dark' : 'light'),
  );
  late final Map<String, Future<String>> _code = {
    for (final group in galleryGroups)
      group.id:
          widget.code?.call(group.id) ??
          rootBundle.loadString('lib/entries/${group.id}.dart'),
  };

  GalleryGroup get _group => galleryGroups.firstWhere(
    (group) => group.id == _routes.section,
    orElse: () => galleryGroups.first,
  );

  GalleryEntry get _entry => _group.entries.firstWhere(
    (entry) => entry.id == _routes.item,
    orElse: () => _group.entries.first,
  );

  @override
  void dispose() {
    _routes.dispose();
    _layout.dispose();
    _look.dispose();
    _appearance.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AppearanceBuilder(
    appearance: _appearance,
    builder: (context, _) => ValueListenableBuilder(
      valueListenable: _look,
      builder: (context, look, _) => MaterialApp.router(
        title: 'caney: every widget',
        debugShowCheckedModeBanner: false,
        theme: themeOf(dark: look.dark, look: look.look),
        routerConfig: _routes.config,
      ),
    ),
  );

  Widget _home(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([_routes, _look]),
    builder: (context, _) => CallbackShortcuts(
      bindings: {chord(LogicalKeyboardKey.keyK): () => _find(context)},
      child: ShellFrame(
        layout: _layout,
        section: _group.id,
        onSection: _routes.go,
        railNames: true,
        breakpoints: const ShellBreakpoints(
          wide: double.infinity,
          panelBeside: 900,
        ),
        topBar: _Bar(look: _look, find: _find),
        sections: [
          for (final group in galleryGroups)
            AppSection(
              id: group.id,
              label: group.label,
              icon: group.icon,
              keep: false,
              side: (context) => SidePane(
                title: group.label,
                body: ListView(
                  children: [
                    for (final entry in group.entries)
                      SideRow(
                        title: entry.title,
                        subtitle: _names(entry),
                        selected: entry == _entry,
                        onTap: () {
                          _routes.go(group.id, entry.id);
                          ShellFrame.of(context).closeNavigation();
                        },
                      ),
                  ],
                ),
              ),
              main: (_) => Stage(
                key: ValueKey(_entry.id),
                entry: _entry,
                look: _look.value,
              ),
            ),
        ],
        bottom: ShellPanel(
          title: 'Code',
          size: 260,
          underMain: true,
          body: (_) => FutureBuilder(
            key: ValueKey(_group.id),
            future: _code[_group.id],
            builder: (context, source) => switch (source) {
              AsyncSnapshot(:final data?) => _Code(codeOf(_entry.id, data)),
              AsyncSnapshot(hasError: true) => const EmptyState(
                title: 'The code could not be read',
                problem: true,
              ),
              _ => const SizedBox(),
            },
          ),
        ),
      ),
    ),
  );

  void _find(BuildContext context) => showCommandPalette(
    context,
    items: [
      for (final group in galleryGroups)
        for (final entry in group.entries)
          CommandItem(
            label: entry.title,
            detail: _names(entry),
            group: group.label,
            icon: group.icon,
            run: () => _routes.go(group.id, entry.id),
          ),
    ],
  );

  static String _names(GalleryEntry entry) => entry.widgets.join(', ');
}

class _Bar extends StatelessWidget {
  const _Bar({required this.look, required this.find});

  final ValueNotifier<StageLook> look;
  final void Function(BuildContext context) find;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: look,
    builder: (context, now, _) {
      void set({bool? dark, bool? finger, bool? rtl}) => look.value = StageLook(
        look: now.look,
        dark: dark ?? now.dark,
        finger: finger ?? now.finger,
        rtl: rtl ?? now.rtl,
        width: now.width,
      );
      return Material(
        color: ShellLook.of(context).bar,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 4),
          child: Row(
            spacing: 4,
            children: [
              if (ShellFrame.of(context).hasNavigation)
                ToolButton(
                  icon: Icons.menu,
                  tooltip: 'Entries',
                  onPressed: ShellFrame.of(context).openNavigation,
                ),
              Expanded(
                child: Text(
                  'caney',
                  style: Theme.of(context).textTheme.titleSmall,
                ),
              ),
              Flexible(
                flex: 2,
                child: Align(
                  alignment: AlignmentDirectional.centerEnd,
                  child: SegmentedChoice(
                    label: 'Width',
                    compact: true,
                    options: const [
                      SegmentOption(value: 0.0, label: 'All'),
                      SegmentOption(value: 1000.0, label: '1000'),
                      SegmentOption(value: 700.0, label: '700'),
                      SegmentOption(value: 390.0, label: '390'),
                    ],
                    selected: now.width ?? 0,
                    onChanged: (width) => look.value = StageLook(
                      look: now.look,
                      dark: now.dark,
                      finger: now.finger,
                      rtl: now.rtl,
                      width: width == 0 ? null : width,
                    ),
                  ),
                ),
              ),
              ToolMenu(
                icon: Icons.palette_outlined,
                tooltip: 'Look',
                items: () => [
                  for (final each in [null, ...BasicLooks.all])
                    ShellMenuItem(
                      label: each?.label ?? "The gallery's own",
                      checked: identical(each, now.look),
                      onPressed: () => look.value = StageLook(
                        look: each,
                        dark: now.dark,
                        finger: now.finger,
                        rtl: now.rtl,
                        width: now.width,
                      ),
                    ),
                ],
              ),
              ToolButton(
                icon: Icons.touch_app_outlined,
                tooltip: 'Room for a finger',
                selected: now.finger,
                onPressed: () => set(finger: !now.finger),
              ),
              ToolButton(
                icon: Icons.format_textdirection_r_to_l,
                tooltip: 'Right to left',
                selected: now.rtl,
                onPressed: () => set(rtl: !now.rtl),
              ),
              ToolButton(
                icon: Icons.dark_mode_outlined,
                tooltip: 'Dark',
                selected: now.dark,
                onPressed: () => set(dark: !now.dark),
              ),
              ToolButton(
                icon: Icons.search,
                tooltip: 'Find an entry',
                keys: ShortcutTable.shown('Mod+K'),
                onPressed: () => find(context),
              ),
            ],
          ),
        ),
      );
    },
  );
}

class _Code extends StatelessWidget {
  const _Code(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Stack(
    children: [
      Positioned.fill(
        child: SingleChildScrollView(
          padding: const EdgeInsets.all(12),
          child: Align(
            alignment: Alignment.topLeft,
            child: Text(
              text,
              textDirection: TextDirection.ltr,
              style: const TextStyle(
                fontFamily: 'monospace',
                fontSize: 12.5,
                height: 1.5,
              ),
            ),
          ),
        ),
      ),
      PositionedDirectional(
        top: 8,
        end: 12,
        child: ToolButton(
          icon: Icons.copy,
          tooltip: 'Copy the code',
          onPressed: () async {
            final notices = ShellNotices.of(context);
            final copied = await copyText(context, text);
            notices.show(
              copied ? 'Copied' : 'It could not be copied',
              kind: copied ? NoticeKind.success : NoticeKind.error,
            );
          },
        ),
      ),
    ],
  );
}
