import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:caney/shell.dart' show ItemTree, ShellMenuItem, TreeController, TreeRow;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart';
import 'package:flutter/services.dart' show KeyDownEvent, LogicalKeyboardKey;
import 'package:material_ui/material_ui.dart';

import '../copy_notice.dart';
import '../files/viewers/file_sample.dart';
import '../files/viewers/file_viewer.dart';
import '../files/viewers/standard_viewers.dart';
import '../files/viewers/text_viewer.dart' show visibleText;
import '../files/workspace_file_drag.dart';
import '../l10n/app_text.dart';
import '../popout/item_windows.dart';
import '../served/host_files.dart';
import '../session_store.dart';
import '../shell/surface.dart';
import '../theme/look.dart';
import '../workspace/open_in.dart';
import '../workspace/open_in_ui.dart';
import 'files_tree.dart';

export '../files/viewers/file_sample.dart' show sizeText;
export '../files/viewers/image_viewer.dart' show ImagePreview, declaredImageSize, imagePixels, imageSide;
export '../files/viewers/text_viewer.dart' show lineLength, markRun, previewLines, visibleText;

/// The most viewers a file's switch shows side by side; with more, the choice is an Open with menu.
const int maxViewerSegments = 4;

/// The files of the session's workspace, on the host the session runs on, to browse, preview, and edit text files or open loaded
/// session instruction files; the host decides what it shows and grants. It opens before any agent has started.
class FilesSurface extends WorkSurface {
  const FilesSurface(this.filesFor, {this.canWrite, this.viewers});

  static const surfaceId = 'files';

  /// The key under which a [FileReveal] waits in the surface's controller for the panel to show.
  static const revealKey = 'reveal';

  /// The files of the host [session] runs on; null where this app cannot reach that host's files.
  final WorkspaceFiles? Function(ChatSession session) filesFor;

  /// Whether the host currently grants writing regular text files; null defaults to true when [WorkspaceFiles] implements
  /// [WorkspaceFileWriter].
  final bool Function()? canWrite;

  /// The viewers a file is shown with; null gives the panel the ones the app ships, with the person's choices kept only while it runs.
  final ViewerRegistry? viewers;

  @override
  String get id => surfaceId;
  @override
  String get title => 'Files';
  @override
  IconData get icon => Icons.folder_open_outlined;
  @override
  List<SurfaceSlot> get placements => const [SurfaceSlot.right];

  @override
  bool available(ChatSession session) => workspaceOf(session) != null && filesFor(session) != null;

  /// The folder the files are shown from: the session's worktree, else its folder.
  static String? workspaceOf(ChatSession session) => session.worktree?.path ?? session.cwd;

  @override
  Widget build(BuildContext context, ChatSession session, SurfaceController controller) {
    final root = workspaceOf(session), files = filesFor(session);
    if (root == null || files == null) return const Center(child: Text('This host\'s files cannot be reached from here.'));
    // Reveal and Open in VS Code are for a workspace on this computer, whose paths its file manager and editor know.
    final here = workspaceOpener.workspaceOf(place: session.place, cwd: session.cwd, endpoint: session.endpoint, peerId: session.peerId).target != null;
    final windows = SurfaceEnvironment.maybeOf(context)?.windows;
    // What the person left open and chosen stays with the session's surface, per workspace; a window's panel starts from nothing.
    final memory = (controller.data['memory $root'] ??= FilesMemory()) as FilesMemory;
    Widget panel({FileReveal? reveal, ValueChanged<String>? onOpenWindow, FilesMemory? kept}) => FilesPanel(
      memory: kept,
      files: files,
      root: root,
      opener: here ? workspaceOpener : null,
      reveal: reveal,
      canWrite: canWrite?.call() ?? true,
      viewers: viewers,
      onOpenWindow: onOpenWindow,
      openInWindow: () => windows?.openInNewWindows ?? false,
    );
    return panel(
      kept: memory,
      reveal: controller.data[revealKey] as FileReveal?,
      onOpenWindow: windows == null || !windows.available
          ? null
          : (path) {
              // One request, shown once: a new object each time the window is drawn would show the file again.
              final reveal = FileReveal(path);
              unawaited(
                showItemWindow(
                  context,
                  windows,
                  key: windowKey(session, path),
                  session: session.id,
                  title: path.substring(path.lastIndexOf(RegExp(r'[\\/]')) + 1),
                  builder: (_) => panel(reveal: reveal),
                ),
              );
            },
    );
  }

  /// The key of the window that shows [path] of [session]'s workspace.
  static String windowKey(ChatSession session, String path) => 'file:${session.id}:$path';
}

/// A request to show one file: each request is its own object, so asking for the same path again shows it again.
final class FileReveal {
  const FileReveal(this.path, {this.section});

  /// The file's path on the host, absolute, exactly as the host names it: a `#` in it is part of the name.
  final String path;

  /// The heading of a Markdown file to focus, by its anchor or its title; null to open the file as it is.
  final String? section;
}

/// The panel's body: the workspace as a tree whose folders are read as they are opened, instruction files loaded for the session, and a
/// file's preview/editor over it.
class FilesPanel extends StatefulWidget {
  const FilesPanel({super.key, required this.files, required this.root, this.opener, this.reveal, this.canWrite = true, this.viewers, this.onOpenWindow, this.openInWindow, this.memory});

  /// Opens a file in a window of its own, given its path; null where there are no windows, which leaves the button out.
  final ValueChanged<String>? onOpenWindow;

  /// Whether a click on a file in the tree shows it in a window of its own (Open in, new windows) rather than in the panel, asked
  /// at the click; only where [onOpenWindow] is given.
  final bool Function()? openInWindow;

  /// The viewers a file can be shown with, and the person's choice among them; null gives the panel its own set of the app's.
  final ViewerRegistry? viewers;

  /// A file to open as soon as the panel shows, and again whenever a new request replaces it.
  final FileReveal? reveal;

  /// What can be done with a path on this computer; null when the files are on another host, where its paths mean nothing here.
  final WorkspaceOpener? opener;

  final WorkspaceFiles files;

  /// The workspace folder as the session names it.
  final String root;

  /// Whether editing is permitted when [files] implements [WorkspaceFileWriter].
  final bool canWrite;

  /// What the panel keeps of this workspace beyond its own life (what is open, chosen and shown); null keeps it for the panel's own.
  final FilesMemory? memory;

  /// How much of a file a preview asks for.
  static const int previewBytes = 256 * 1024;

  /// How long after a press on a file the panel waits for a second press before it shows the file, where a file can be opened in a
  /// window of its own.
  static const Duration doublePress = Duration(milliseconds: 300);

  @override
  State<FilesPanel> createState() => _FilesPanelState();
}

class _FilesPanelState extends State<FilesPanel> {
  FilesMemory? _ownMemory;
  FilesMemory get _memory => widget.memory ?? (_ownMemory ??= FilesMemory());

  late FolderLoader _loader;
  late TreeController _tree;
  final TextEditingController _filterText = TextEditingController();
  final FocusScopeNode _treeScope = FocusScopeNode(debugLabel: 'files tree');

  /// The top of the workspace, null while it is being read or could not be.
  List<FileNode>? _roots;
  int _rootRequest = 0;
  List<HostInstructionFile> _instructions = const [];

  /// What marks a file the session loads as instructions, by its path with `/` for a separator.
  Map<String, HostInstructionFile> _marks = const {};

  /// Why the top of the workspace could not be read; a file that is gone is [_notice].
  String? _problem;
  String? _notice;
  bool _loading = true;
  String? _opening;
  bool _editing = false;
  bool _saving = false;
  String? _saveProblem;
  TextEditingController? _editor;
  String _initialEditText = '';

  /// A file chosen and not yet shown, while a second press may still come.
  Timer? _pending;

  /// The last file opened in a window by a press, so that the second press of a double press does not open it again.
  String? _windowed;
  Timer? _windowedAgain;

  HostFileRead? get _file => _memory.file;
  set _file(HostFileRead? value) => _memory.file = value;
  String? get _fileProblem => _memory.fileProblem;
  set _fileProblem(String? value) => _memory.fileProblem = value;

  WorkspaceFileWriter? get _writer => widget.canWrite && widget.files is WorkspaceFileWriter ? widget.files as WorkspaceFileWriter : null;

  /// The heading of a document to open at, asked for by a reveal.
  String? _focusSection;

  ViewerRegistry? _own;

  ViewerRegistry get _viewers => widget.viewers ?? (_own ??= standardViewerRegistry());

  @override
  void initState() {
    super.initState();
    _viewers.addListener(_viewersChanged);
    _loader = FolderLoader(widget.files, _memory, widget.root);
    _tree = _newTree();
    _filterText.text = _memory.filter;
    unawaited(_start());
  }

  TreeController _newTree() {
    final memory = _memory;
    late final TreeController tree;
    tree = TreeController(memory.turned)..addListener(() => memory.turned = tree.turned);
    return tree;
  }

  void _viewersChanged() {
    if (mounted) setState(() {});
  }

  @override
  void dispose() {
    _pending?.cancel();
    _windowedAgain?.cancel();
    _viewers.removeListener(_viewersChanged);
    _own?.dispose();
    _editor?.dispose();
    _tree.dispose();
    _filterText.dispose();
    _treeScope.dispose();
    super.dispose();
  }

  Future<void> _start() async {
    await Future.wait([_loadRoots(), _loadInstructions()]);
    final reveal = widget.reveal;
    if (!mounted) return;
    if (reveal != null && !identical(_memory.revealed, reveal)) {
      await _reveal(reveal);
    } else {
      _showChosen();
    }
  }

  /// Brings the chosen row back into view, opening what it is in: where the panel was left, after it was hidden or moved.
  void _showChosen() {
    final chosen = _memory.selected;
    final within = chosen == null ? null : _loader.within(chosen);
    if (chosen != null && within != null) _tree.show(chosen, within: within.take(within.length - 1));
  }

  Future<void> _loadRoots() async {
    final request = ++_rootRequest;
    final loader = _loader;
    setState(() {
      _loading = true;
      _problem = null;
    });
    try {
      final roots = await loader.list(null);
      if (!mounted || request != _rootRequest) return;
      setState(() {
        _roots = roots;
        _loading = false;
      });
    } on FolderRefused catch (error) {
      if (!mounted || request != _rootRequest) return;
      setState(() {
        _roots = null;
        _problem = error.message;
        _loading = false;
      });
    }
  }

  Future<void> _loadInstructions() async {
    final files = widget.files;
    if (files is WorkspaceInstructionFiles) {
      try {
        final found = await (files as WorkspaceInstructionFiles).instructionFiles(widget.root);
        if (mounted) {
          setState(() {
            _instructions = found;
            _marks = {for (final doc in found) _flat(doc.path): doc};
          });
        }
      } on Object {
        // Optional discovery: folder listing still works if fs/instructions is unsupported or refused.
      }
      return;
    }
    if (mounted && _instructions.isNotEmpty) {
      setState(() {
        _instructions = const [];
        _marks = const {};
      });
    }
  }

  static String _flat(String path) => path.replaceAll('\\', '/');

  void _stopEditing() {
    _editor?.dispose();
    _editor = null;
    _editing = false;
    _saving = false;
    _saveProblem = null;
    _initialEditText = '';
  }

  /// Opens the folders the file is in, lists the one holding [reveal]'s file and opens the file, or says it is not there.
  Future<void> _reveal(FileReveal reveal) async {
    _memory.revealed = reveal;
    final path = reveal.path;
    final cut = path.lastIndexOf(RegExp(r'[\\/]'));
    final name = path.substring(cut + 1);
    setState(() {
      _file = null;
      _notice = null;
      _stopEditing();
    });
    final within = _loader.within(path);
    final folder = within == null ? (cut > 0 ? path.substring(0, cut) : widget.root) : (within.length > 1 ? within[within.length - 2] : widget.root);
    final List<HostFolderEntry> entries;
    try {
      entries = await _loader.entries(folder);
    } on FolderRefused catch (error) {
      if (mounted && widget.reveal == reveal) setState(() => _notice = error.message);
      return;
    }
    if (!mounted || widget.reveal != reveal) return;
    final entry = entries.where((each) => !each.isFolder && each.name == name).firstOrNull;
    if (entry == null) {
      setState(() => _notice = context.t('files.gone', {'path': visibleText(path)}));
      return;
    }
    if (within != null) {
      _memory.selected = entry.path;
      _tree.show(entry.path, within: within.take(within.length - 1));
    }
    await _openFilePath(entry.path, entry.name, section: reveal.section);
  }

  @override
  void didUpdateWidget(FilesPanel old) {
    super.didUpdateWidget(old);
    if (old.viewers != widget.viewers) {
      (old.viewers ?? _own)?.removeListener(_viewersChanged);
      _viewers.addListener(_viewersChanged);
    }
    if (old.files != widget.files || old.root != widget.root || old.memory != widget.memory) {
      _pending?.cancel();
      if (old.memory == widget.memory) _memory.file = null;
      _tree.dispose();
      _loader = FolderLoader(widget.files, _memory, widget.root);
      if (old.files != widget.files) _memory.forget();
      _tree = _newTree();
      _filterText.text = _memory.filter;
      _roots = null;
      _problem = null;
      _notice = null;
      _fileProblem = null;
      _instructions = const [];
      _marks = const {};
      _stopEditing();
      unawaited(_start());
    } else if (widget.reveal != null && widget.reveal != old.reveal) {
      unawaited(_reveal(widget.reveal!));
    }
  }

  /// Reads everything again: the top of the workspace, each folder that is open and the instruction files. What is open and chosen stays.
  void _reload() {
    _memory.forget();
    _tree.reload();
    unawaited(_loadRoots());
    unawaited(_loadInstructions());
  }

  bool get _opensWindow => widget.onOpenWindow != null && (widget.openInWindow?.call() ?? false);

  void _toggle(FileNode node) {
    (_memory.turned[node.id] ?? false) ? _tree.close(node.id) : _tree.open(node.id);
  }

  /// One press on a row: a folder opens or closes, a row of more shows more, and a file is shown where the person chose to open things.
  /// Where a file may also open in a window, a second press soon after is waited for first.
  void _choose(FileNode node) {
    if (node.isMore) return _more(node);
    setState(() => _memory.selected = node.id);
    if (node.isFolder) return _toggle(node);
    _pending?.cancel();
    if (_opensWindow) return _window(node.path);
    final entry = node.entry!;
    if (widget.onOpenWindow == null) {
      unawaited(_openFilePath(entry.path, entry.name));
      return;
    }
    _pending = Timer(FilesPanel.doublePress, () => unawaited(_openFilePath(entry.path, entry.name)));
  }

  /// A second press, or Enter on the chosen row: a file opens in a window of its own where there are windows, else it is shown.
  void _openNode(FileNode node) {
    if (node.isMore || node.isFolder) return;
    _pending?.cancel();
    final entry = node.entry!;
    if (widget.onOpenWindow == null) return unawaited(_openFilePath(entry.path, entry.name));
    _window(entry.path);
  }

  void _window(String path) {
    if (_windowed == path) return;
    _windowed = path;
    _windowedAgain?.cancel();
    _windowedAgain = Timer(const Duration(milliseconds: 600), () => _windowed = null);
    widget.onOpenWindow!(path);
  }

  void _more(FileNode node) {
    final path = node.path;
    _memory.most[path] = node.shown + filesPerPart;
    if (node.parent == null) {
      unawaited(_loadRoots());
    } else {
      _tree.reload(path);
    }
  }

  /// Reads [file] to its end so that what is edited is the whole file.
  Future<void> _loadWhole(WorkspaceFileWriter writer, HostFileRead file) async {
    setState(() => _fileProblem = null);
    try {
      final whole = await writer.readWhole(file.path);
      if (mounted && _file?.path == file.path) setState(() => _file = whole);
    } on Object catch (error) {
      if (mounted) setState(() => _saveProblem = FolderLoader.said(error));
    }
  }

  Future<void> _openFilePath(String path, String name, {String? section}) async {
    setState(() {
      _opening = path;
      _fileProblem = null;
      _focusSection = section;
      _stopEditing();
    });
    try {
      final read = await widget.files.readFile(path, maxBytes: FilesPanel.previewBytes);
      if (!mounted || _opening != path) return;
      setState(() {
        _file = read;
        _opening = null;
      });
    } on Object catch (error) {
      if (!mounted || _opening != path) return;
      setState(() {
        _file = HostFileRead(path: path, name: name, size: 0, kind: 'binary', truncated: false);
        _fileProblem = FolderLoader.said(error);
        _opening = null;
      });
    }
  }

  /// Back from a file to the tree, which is as it was left, with the keyboard on it.
  void _back() {
    setState(() {
      _file = null;
      _fileProblem = null;
      _stopEditing();
    });
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _treeScope.traversalDescendants.where((each) => each.canRequestFocus).firstOrNull?.requestFocus();
    });
  }

  void _beginEdit(HostFileRead file, List<int> bytes) {
    final text = decodeFileText(bytes);
    _editor?.dispose();
    _editor = TextEditingController(text: text)
      ..addListener(() {
        if (mounted && _editing) setState(() {});
      });
    setState(() {
      _initialEditText = text;
      _saveProblem = null;
      _editing = true;
    });
  }

  Future<void> _saveEdit(HostFileRead file) async {
    final writer = _writer;
    final editor = _editor;
    if (writer == null || editor == null || _saving) return;
    final nextText = editor.text;
    setState(() {
      _saving = true;
      _saveProblem = null;
    });
    try {
      final size = await writer.writeFile(file.path, nextText);
      if (!mounted) return;
      final savedBytes = Uint8List.fromList(utf8.encode(nextText));
      setState(() {
        _file = HostFileRead(
          path: file.path,
          name: file.name,
          size: size,
          kind: 'text',
          truncated: false,
          mime: file.mime,
          bytes: savedBytes,
        );
        _stopEditing();
      });
      unawaited(_loadInstructions());
    } on Object catch (error) {
      if (!mounted) return;
      setState(() {
        _saving = false;
        _saveProblem = FolderLoader.said(error);
      });
    }
  }

  /// The workspace actions offered for [path]: Reveal in the file manager, Open in VS Code.
  List<Widget> _actions(BuildContext context, String? path) {
    final opener = widget.opener;
    if (opener == null || path == null) {
      return const [];
    }
    final target = WorkspaceTarget(path, item: true);
    return [
      for (final action in opener.actionsFor(WorkspaceContext.files, target))
        IconButton(
          key: ValueKey('files action ${action.id}'),
          tooltip: action.label,
          icon: Icon(action.icon, size: 18),
          onPressed: () => unawaited(runWorkspaceAction(context, action, target)),
        ),
    ];
  }

  /// What a row offers: what a press does, a window, the message, the path, the terminal, and what the host can start for it.
  List<ShellMenuItem> _menu(FileNode node) {
    if (node.isMore) return const [];
    final t = context.t;
    final env = SurfaceEnvironment.maybeOf(context);
    final entry = node.entry!;
    final attach = env?.onAttachFile;
    final terminal = env?.onShowInTerminal;
    final opener = widget.opener;
    final target = WorkspaceTarget(entry.path, item: true);
    return [
      if (node.isFolder) ...[
        ShellMenuItem(label: t(_memory.turned[node.id] ?? false ? 'files.close' : 'files.open'), icon: Icons.folder_open_outlined, onPressed: () => _toggle(node)),
        ShellMenuItem(
          label: t('files.read_again'),
          icon: Icons.refresh,
          onPressed: () {
            _memory.listed.remove(entry.path);
            _memory.loops.remove(entry.path);
            _tree.reload(node.id);
          },
        ),
      ] else ...[
        ShellMenuItem(
          label: t('files.open'),
          icon: Icons.insert_drive_file_outlined,
          onPressed: () {
            setState(() => _memory.selected = node.id);
            unawaited(_openFilePath(entry.path, entry.name));
          },
        ),
        if (widget.onOpenWindow != null) ShellMenuItem(label: t('files.open_window'), icon: Icons.open_in_new, onPressed: () => _window(entry.path)),
        if (attach != null)
          ShellMenuItem(
            label: t('files.add_message'),
            icon: Icons.attach_file,
            onPressed: () => unawaited(attach(_dragOf(entry))),
          ),
      ],
      ShellMenuItem(
        label: t('files.copy_path'),
        icon: Icons.copy,
        onPressed: () => unawaited(copyWithNotice(context, entry.path, done: t('files.path_copied', {'path': visibleText(entry.path)}))),
      ),
      if (terminal != null) ShellMenuItem(label: t('files.show_terminal'), icon: Icons.terminal, onPressed: () => terminal(entry.path)),
      if (opener != null) ...[
        for (final action in opener.actionsFor(WorkspaceContext.files, target))
          ShellMenuItem(label: action.label, icon: action.icon, onPressed: () => unawaited(runWorkspaceAction(context, action, target))),
      ],
    ];
  }

  WorkspaceFileDrag _dragOf(HostFolderEntry entry) => WorkspaceFileDrag(
    name: entry.name,
    path: entry.path,
    read: () => widget.files.readFile(entry.path, maxBytes: WorkspaceFileDrag.readLimit),
  );

  @override
  Widget build(BuildContext context) {
    final file = _file;
    return CallbackShortcuts(
      bindings: {const SingleActivator(LogicalKeyboardKey.f5): _reload},
      child: Focus(
        canRequestFocus: false,
        child: Material(
          color: context.shellLook.rail,
          child: Stack(
            fit: StackFit.expand,
            children: [
              // The tree stays where it is while a file is shown over it, so that its open folders and its place are as they were.
              Offstage(offstage: file != null, child: ExcludeFocus(excluding: file != null, child: _listView(context))),
              if (file != null) _preview(context, file),
            ],
          ),
        ),
      ),
    );
  }

  Widget _listView(BuildContext context) {
    final muted = TextStyle(color: context.chatLook.muted, fontSize: 12);
    final t = context.t;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 4, 8, 0),
          child: Row(
            children: [
              Expanded(
                child: Text(t('files.workspace'), key: const ValueKey('files where'), overflow: TextOverflow.ellipsis),
              ),
              ..._actions(context, widget.root),
              IconButton(
                key: const ValueKey('files refresh'),
                tooltip: t('files.reload'),
                icon: const Icon(Icons.refresh, size: 18),
                onPressed: _reload,
              ),
            ],
          ),
        ),
        Padding(
          padding: const EdgeInsets.fromLTRB(12, 0, 12, 6),
          child: Focus(
            canRequestFocus: false,
            onKeyEvent: (node, event) {
              if (event is! KeyDownEvent || event.logicalKey != LogicalKeyboardKey.escape || _filterText.text.isEmpty) return KeyEventResult.ignored;
              _setFilter('');
              return KeyEventResult.handled;
            },
            child: TextField(
              key: const ValueKey('files filter'),
              controller: _filterText,
              onChanged: _setFilter,
              decoration: InputDecoration(
                isDense: true,
                hintText: t('files.filter'),
                prefixIcon: const Icon(Icons.search, size: 18),
                suffixIcon: _filterText.text.isEmpty
                    ? null
                    : IconButton(
                        key: const ValueKey('files filter clear'),
                        tooltip: t('files.filter_clear'),
                        icon: const Icon(Icons.close, size: 16),
                        onPressed: () => _setFilter(''),
                      ),
              ),
            ),
          ),
        ),
        const Divider(height: 1),
        if (_loading) const LinearProgressIndicator(minHeight: 2),
        Expanded(child: _body(context, muted)),
      ],
    );
  }

  void _setFilter(String text) {
    if (_filterText.text != text) _filterText.text = text;
    setState(() => _memory.filter = text);
  }

  Widget _body(BuildContext context, TextStyle muted) {
    final t = context.t;
    final problem = _problem;
    if (problem != null) {
      return Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(problem, key: const ValueKey('files problem')),
            const SizedBox(height: 8),
            OutlinedButton(key: const ValueKey('files retry'), onPressed: () => unawaited(_loadRoots()), child: Text(t('shell.try_again'))),
          ],
        ),
      );
    }
    final roots = _roots;
    if (roots == null) return const SizedBox.shrink();
    if (roots.isEmpty && _instructions.isEmpty) return Center(child: Text(t('files.nothing'), style: muted));
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (_notice != null)
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 8, 16, 0),
            child: Text(_notice!, key: const ValueKey('files problem'), style: TextStyle(color: Theme.of(context).colorScheme.error, fontSize: 12)),
          ),
        if (_instructions.isNotEmpty) ...[
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 10, 16, 4),
            child: Align(
              alignment: AlignmentDirectional.centerStart,
              child: Text('Instructions', key: const ValueKey('files instructions'), style: muted.copyWith(fontWeight: FontWeight.w600)),
            ),
          ),
          ConstrainedBox(
            constraints: const BoxConstraints(maxHeight: 150),
            child: ListView(
              shrinkWrap: true,
              children: [
                for (final doc in _instructions)
                  ListTile(
                    key: ValueKey('files instruction ${doc.name}'),
                    dense: true,
                    leading: const Icon(Icons.description_outlined, size: 18),
                    title: Text(visibleText(doc.name), overflow: TextOverflow.ellipsis),
                    subtitle: Text([doc.scope, ...doc.agents].join(' · '), style: muted),
                    trailing: _opening == doc.path ? const SizedBox(width: 14, height: 14, child: CircularProgressIndicator(strokeWidth: 2)) : null,
                    onTap: () => _opensWindow ? _window(doc.path) : unawaited(_openFilePath(doc.path, doc.name)),
                  ),
              ],
            ),
          ),
          const Divider(height: 1),
        ],
        if (roots.isEmpty)
          Padding(
            padding: const EdgeInsets.all(16),
            child: Text(t('files.nothing_else'), style: muted),
          )
        else
          Expanded(child: _treeView(context, roots)),
      ],
    );
  }

  Widget _treeView(BuildContext context, List<FileNode> roots) {
    final attach = SurfaceEnvironment.maybeOf(context)?.onAttachFile;
    return FocusScope(
      node: _treeScope,
      child: ItemTree<FileNode>(
        key: ValueKey('files tree ${widget.root}'),
        label: context.t('files.tree_label'),
        roots: roots,
        children: (node) => node.isFolder && !_memory.loops.contains(node.path) ? null : const [],
        load: _loader.list,
        itemId: (node) => node.id,
        name: (node) => node.isMore ? context.t('files.more') : visibleText(node.entry!.name),
        selected: _memory.selected,
        onSelect: _choose,
        onOpen: _openNode,
        controller: _tree,
        filter: _memory.filter,
        menu: _menu,
        drag: attach == null ? null : (node) => node.isMore || node.isFolder ? null : _dragOf(node.entry!),
        row: _row,
      ),
    );
  }

  TreeRow _row(BuildContext context, FileNode node) {
    if (node.isMore) return const TreeRow(leading: Icon(Icons.more_horiz, size: 18));
    final entry = node.entry!;
    final mark = _marks[_flat(entry.path)];
    final looped = node.isFolder && _memory.loops.contains(entry.path);
    return TreeRow(
      leading: Icon(
        entry.isFolder
            ? (_memory.turned[node.id] ?? false ? Icons.folder_open_outlined : Icons.folder_outlined)
            : mark != null
            ? Icons.description_outlined
            : Icons.insert_drive_file_outlined,
        size: 18,
      ),
      subtitle: mark != null ? [mark.scope, ...mark.agents].join(' · ') : (looped ? context.t('files.loop') : null),
      trailing: [if (_opening == entry.path) const SizedBox(width: 14, height: 14, child: CircularProgressIndicator(strokeWidth: 2))],
    );
  }

  Widget _preview(BuildContext context, HostFileRead file) {
    final muted = TextStyle(color: context.chatLook.muted, fontSize: 12);
    final bytes = file.bytes;
    final writer = _writer;
    final dirty = _editing && (_editor?.text ?? '') != _initialEditText;
    final sample = FileSample.of(file);
    final registry = _viewers;
    final type = registry.typeOf(sample);
    final viewer = _fileProblem == null ? registry.choose(sample, type: type, section: _focusSection) : null;
    final options = _fileProblem == null ? [for (final each in registry.matching(sample, type: type)) if (!each.fallback) each] : const <FileViewer>[];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(8, 4, 12, 4),
          child: Row(
            children: [
              IconButton(
                key: const ValueKey('files back'),
                tooltip: 'Back to the folder',
                icon: const Icon(Icons.arrow_back, size: 18),
                onPressed: _saving ? null : _back,
              ),
              Expanded(
                child: Text(visibleText(file.name), key: const ValueKey('files name'), overflow: TextOverflow.ellipsis),
              ),
              if (_editing) ...[
                TextButton(
                  key: const ValueKey('files cancel'),
                  onPressed: _saving ? null : () => setState(_stopEditing),
                  child: const Text('Cancel'),
                ),
                const SizedBox(width: 4),
                FilledButton(
                  key: const ValueKey('files save'),
                  onPressed: _saving || !dirty ? null : () => unawaited(_saveEdit(file)),
                  child: Text(_saving ? 'Saving…' : 'Save'),
                ),
              ] else ...[
                if (writer != null && _fileProblem == null && file.kind == 'text' && bytes != null)
                  if (!file.truncated)
                    IconButton(
                      key: const ValueKey('files edit'),
                      tooltip: 'Edit file',
                      icon: const Icon(Icons.edit_outlined, size: 18),
                      onPressed: () => _beginEdit(file, bytes),
                    )
                  else
                    TextButton(
                      key: const ValueKey('files load full'),
                      onPressed: () => unawaited(_loadWhole(writer, file)),
                      child: const Text('Load all to edit'),
                    ),
                if (widget.onOpenWindow != null)
                  IconButton(
                    key: const ValueKey('files window'),
                    tooltip: context.t('window.open'),
                    icon: const Icon(Icons.open_in_new, size: 18),
                    onPressed: () => widget.onOpenWindow!(file.path),
                  ),
                ..._actions(context, file.path),
                if (_fileProblem == null) Text(sizeText(file.size), style: muted),
              ],
            ],
          ),
        ),
        const Divider(height: 1),
        if (!_editing && viewer != null && options.length > 1)
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 4),
            child: Align(
              alignment: Alignment.centerRight,
              child: options.length <= maxViewerSegments
                  ? SegmentedButton<String>(
                      key: const ValueKey('viewer switch'),
                      segments: [
                        for (final each in options)
                          ButtonSegment<String>(value: each.id, label: Text(each.labelFor(context), key: ValueKey('viewer switch ${each.id}'), style: const TextStyle(fontSize: 11))),
                      ],
                      selected: {viewer.id},
                      showSelectedIcon: false,
                      onSelectionChanged: (choice) {
                        setState(() => _focusSection = null);
                        unawaited(registry.choices.choose(type, choice.first));
                      },
                    )
                  : PopupMenuButton<String>(
                      key: const ValueKey('viewer menu'),
                      tooltip: context.t('files.viewer.open_with_tip'),
                      initialValue: viewer.id,
                      onSelected: (choice) {
                        setState(() => _focusSection = null);
                        unawaited(registry.choices.choose(type, choice));
                      },
                      itemBuilder: (context) => [
                        for (final each in options)
                          CheckedPopupMenuItem<String>(
                            key: ValueKey('viewer menu ${each.id}'),
                            value: each.id,
                            checked: each.id == viewer.id,
                            child: Text(each.labelFor(context)),
                          ),
                      ],
                      child: Padding(
                        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 6),
                        child: Row(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            Text(context.t('files.viewer.open_with'), style: const TextStyle(fontSize: 11)),
                            const SizedBox(width: 4),
                            Text(viewer.labelFor(context), key: const ValueKey('viewer menu current'), style: const TextStyle(fontSize: 11, fontWeight: FontWeight.w600)),
                            const Icon(Icons.arrow_drop_down, size: 18),
                          ],
                        ),
                      ),
                    ),
            ),
          ),
        if (_saveProblem != null)
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 8, 16, 0),
            child: Text(
              _saveProblem!,
              key: const ValueKey('files save error'),
              style: TextStyle(color: Theme.of(context).colorScheme.error, fontSize: 12),
            ),
          ),
        if (!_editing && file.truncated && bytes != null && file.kind == 'text')
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 8, 16, 0),
            child: Text(
              'Showing the first ${sizeText(bytes.length)} of ${sizeText(file.size)}.',
              key: const ValueKey('files truncated'),
              style: muted,
            ),
          ),
        Expanded(
          child: _editing
              ? Padding(
                  padding: const EdgeInsets.all(16),
                  child: TextField(
                    key: const ValueKey('files editor'),
                    controller: _editor,
                    expands: true,
                    maxLines: null,
                    minLines: null,
                    textAlignVertical: TextAlignVertical.top,
                    style: const TextStyle(fontFamily: CanoaLook.monospaceFont, fontSize: 12),
                    decoration: const InputDecoration(
                      border: OutlineInputBorder(),
                      isDense: true,
                    ),
                  ),
                )
              : _fileProblem != null
              ? SingleChildScrollView(padding: const EdgeInsets.all(16), child: Text(_fileProblem!, key: const ValueKey('files problem')))
              : viewer == null
              ? const SizedBox.shrink()
              : viewer.build(context, FileViewRequest(sample: sample, type: type, section: _focusSection)),
        ),
      ],
    );
  }
}
