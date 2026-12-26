import 'dart:async';

import '../desktop/control_client.dart' show ControlFailed;
import '../l10n/app_text.dart';
import '../served/host_files.dart';

/// The most entries of one folder the tree lists before a row offers more; each press of it adds as many again.
const int filesPerPart = 500;

/// What a host's refusal or silence says of a folder, in words for the row that could not be read.
final class FolderRefused implements Exception {
  const FolderRefused(this.message);

  final String message;

  @override
  String toString() => message;
}

/// What the panel keeps of one workspace for as long as the session has its Files surface open: the folders read, what is open and
/// chosen, and the file being shown. A panel hidden, moved or drawn again starts from it.
final class FilesMemory {
  /// What was opened (true) and closed (false) in the tree, by the folder's path.
  Map<String, bool> turned = {};

  /// The path of the chosen row.
  String? selected;

  /// The file shown over the tree, and why it could not be read.
  HostFileRead? file;
  String? fileProblem;

  /// The request that last showed a file, so that a panel drawn again does not show it again.
  Object? revealed;

  /// The text in the filter.
  String filter = '';

  /// The entries of each folder read, whole, by its path: a part of them is what the tree shows.
  final Map<String, List<HostFolderEntry>> listed = {};

  /// Each folder's path as the host resolved it, to tell a link that leads back into what it is in.
  final Map<String, String> resolved = {};

  /// The folders whose listing leads back into a folder they are in.
  final Set<String> loops = {};

  /// How many entries of a folder show, where more than [filesPerPart] were asked for.
  final Map<String, int> most = {};

  /// What was read of the host is forgotten, so the next listing asks again; what is open and chosen stays.
  void forget() {
    listed.clear();
    resolved.clear();
    loops.clear();
  }
}

/// One row of the tree: an entry of a folder, or the row that shows more of a folder that has very many.
final class FileNode {
  FileNode(HostFolderEntry this.entry, {this.parent}) : of = null, shown = 0;

  FileNode.more(String this.of, this.shown, {this.parent}) : entry = null;

  final HostFolderEntry? entry;

  /// For a row of more: the folder it belongs to and how many of its entries show above it.
  final String? of;
  final int shown;

  /// The folder this is in; null at the top of the workspace.
  final FileNode? parent;

  bool get isMore => entry == null;
  bool get isFolder => entry?.isFolder ?? false;

  /// The path of the entry, or of the folder a row of more belongs to.
  String get path => entry?.path ?? of!;

  /// What tells it from every other row; a row of more has its count in it, so that the keyboard goes to the first new row.
  String get id => entry?.path ?? '$of/more $shown';
}

/// Lists the folders of one workspace for the tree: a folder as it is opened, in parts where it has very many entries, with what was
/// read kept in [memory].
final class FolderLoader {
  FolderLoader(this.files, this.memory, this.root);

  final WorkspaceFiles files;
  final FilesMemory memory;
  final String root;

  /// The newest request for each folder; an answer that is not its folder's newest is not kept.
  final Map<String, int> _latest = {};

  /// The words for a request that failed: the host's own for a refusal.
  static String said(Object error) => error is ControlFailed ? error.message : AppText.current('files.unreachable');

  /// The entries of the folder at [path], from memory or the host.
  Future<List<HostFolderEntry>> entries(String path) async {
    final known = memory.listed[path];
    if (known != null) return known;
    final token = _latest[path] = (_latest[path] ?? 0) + 1;
    final HostFolderListing listing;
    try {
      listing = await files.listFolders(path: path, files: true);
    } on Object catch (error) {
      throw FolderRefused(said(error));
    }
    if (_latest[path] == token) {
      memory.listed[path] = listing.entries;
      memory.resolved[path] = listing.path ?? path;
    }
    return listing.entries;
  }

  /// The rows inside [folder], or at the top of the workspace for null: the first part of them, then a row of more when there are
  /// more. A folder that is a link back into one of the folders it is in has none.
  Future<List<FileNode>> list(FileNode? folder) async {
    final path = folder?.path ?? root;
    final all = await entries(path);
    if (folder != null && _leadsBack(folder)) {
      memory.loops.add(folder.path);
      return const [];
    }
    final most = memory.most[path] ?? filesPerPart;
    return [
      for (final entry in all.take(most)) FileNode(entry, parent: folder),
      if (all.length > most) FileNode.more(path, most, parent: folder),
    ];
  }

  /// Whether [folder] is, as the host resolved it, the workspace or a folder it is in.
  bool _leadsBack(FileNode folder) {
    final mine = memory.resolved[folder.path];
    if (mine == null) return false;
    if (memory.resolved[root] == mine) return true;
    for (var up = folder.parent; up != null; up = up.parent) {
      if (memory.resolved[up.path] == mine) return true;
    }
    return false;
  }

  /// The paths from the first folder below the workspace down to [path] itself, outermost first: null when [path] is not in
  /// the workspace. Both kinds of separator are taken for a workspace named with a drive or a backslash.
  List<String>? within(String path) {
    final windows = root.contains('\\') || RegExp(r'^[A-Za-z]:').hasMatch(root);
    String flat(String text) => windows ? text.replaceAll('\\', '/') : text;
    var base = flat(root);
    while (base.length > 1 && base.endsWith('/')) {
      base = base.substring(0, base.length - 1);
    }
    final given = flat(path);
    final same = windows ? given.toLowerCase().startsWith('${base.toLowerCase()}/') : given.startsWith('$base/');
    if (!same) return null;
    final names = given.substring(base.length + 1).split('/').where((part) => part.isNotEmpty).toList();
    if (names.isEmpty) return null;
    final separator = windows ? '\\' : '/';
    final top = root.endsWith('/') || root.endsWith('\\') ? root.substring(0, root.length - 1) : root;
    return [for (var at = 1; at <= names.length; at++) '$top$separator${names.take(at).join(separator)}'];
  }
}
