import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../settings/shell_settings.dart' show HostShell;
import 'terminal_clipboard.dart' show SystemTerminalClipboard;
import 'terminal_surface.dart';

/// A host a shell can be opened on from the Terminal section: this computer, the host that served the page, or a saved Canoa host.
final class TerminalTarget {
  const TerminalTarget({
    required this.id,
    required this.name,
    required this.kind,
    required this.access,
  });

  final String id;
  final String name;

  /// What the host is, as the Hosts section words it.
  final String kind;

  /// Asks the host what it offers: shells on it, or the reason it offers none. Asked once and kept until the person asks again.
  final Future<TerminalAccess> Function() access;
}

/// The shells opened in one folder of one host, as the Terminal surface keeps a conversation's: tabs, and a split in any of them.
final class TerminalGroup {
  TerminalGroup(this.target, this.cwd, this.workspace, {this.shell});

  final TerminalTarget target;

  /// The folder the shells start in; null for the host's default.
  final String? cwd;

  /// The id of the shell they run, one the host listed; null for the host's own choice.
  final String? shell;
  final TerminalWorkspaceHandle workspace;

  String get key => '${target.id}\u0000${cwd ?? ''}\u0000${shell ?? ''}';
}

/// The Terminal section's state: the shells the person opened with no conversation, grouped by host and folder, and what each host
/// said when asked for one. Shells belong to their host's link and end with the group or the app.
class TerminalSectionController extends ChangeNotifier {
  TerminalSectionController({
    required this.targets,
    this.workspaces = _none,
    this.selected = _nothing,
    this.kit = TerminalSurface.load,
  });

  /// Loads the terminal's library, where a shell's screen and emulator are; asked for when the first shell of the section is opened.
  final Future<TerminalImpl> Function() kit;

  /// The hosts offered now, in the order the Hosts section lists them.
  final List<TerminalTarget> Function() targets;

  /// The folders the conversations on a host use, offered when a shell is opened.
  final List<String> Function(String targetId) workspaces;

  /// The host and folder of the conversation now selected, which a new shell starts in unless the person says otherwise; null when
  /// none is selected or its host offers no shell here.
  final ({String target, String folder})? Function() selected;

  static ({String target, String folder})? _nothing() => null;

  static List<String> _none(String _) => const [];

  final List<TerminalGroup> groups = [];
  final Map<String, TerminalAccess> _access = {};
  final Map<String, Future<TerminalAccess>> _asking = {};
  TerminalGroup? _shown;
  bool _disposed = false;

  /// Why the last New shell was refused, in the host's words; cleared by the next try that works.
  String? refusal;

  /// What each host said when asked, by target id: absent until it has been.
  TerminalAccess? accessOf(String targetId) => _access[targetId];

  bool isAsking(String targetId) => _asking.containsKey(targetId);

  TerminalGroup? get shown =>
      groups.contains(_shown) ? _shown : groups.firstOrNull;

  void show(TerminalGroup group, [Object? tab]) {
    if (!groups.contains(group)) return;
    _shown = group;
    refusal = null;
    if (tab != null) group.workspace.activateTab(tab);
    notifyListeners();
  }

  /// Asks every host now listed what it offers, once each, so the index says which will open a shell before one is tried.
  void askHosts() {
    for (final target in targets()) {
      if (!_access.containsKey(target.id)) unawaited(_ask(target));
    }
  }

  /// Forgets what [targetId] said and asks it again: its grants may have changed.
  Future<void> askAgain(String targetId) {
    final target = targets().where((each) => each.id == targetId).firstOrNull;
    _access.remove(targetId);
    return target == null ? Future.value() : _ask(target);
  }

  Future<TerminalAccess> _ask(TerminalTarget target) {
    final known = _access[target.id];
    if (known != null) return Future.value(known);
    final asking = _asking[target.id] ??= () async {
      await Future<void>.value();
      TerminalAccess answer;
      try {
        answer = await target.access();
      } on Object catch (error) {
        answer = TerminalRefused(
          '${target.name} could not be asked for a terminal: $error',
        );
      }
      _asking.remove(target.id);
      if (_disposed) return answer;
      _access[target.id] = answer;
      notifyListeners();
      return answer;
    }();
    // The question is under way once it is recorded: say so to what draws it.
    scheduleMicrotask(() => _disposed ? null : notifyListeners());
    return asking;
  }

  /// The shells [targetId]'s host lists for a new terminal to name; none when it offers no terminal or lists none.
  Future<List<HostShell>> shellsOf(String targetId) async {
    final target = targets().where((each) => each.id == targetId).firstOrNull;
    if (target == null) return const [];
    final access = await _ask(target);
    return access is TerminalOnHost ? access.host.shells() : const [];
  }

  /// A new shell on [targetId] in [cwd] (the host's default when null or empty) running [shell] (an id the host listed; its own
  /// choice when null): in the group for that triple, which is made when it is the first. A host that offers none leaves [refusal]
  /// and returns null.
  Future<TerminalGroup?> open(
    String targetId,
    String? cwd, {
    String? shell,
  }) async {
    final target = targets().where((each) => each.id == targetId).firstOrNull;
    if (target == null) {
      refusal = 'That host is not listed any more.';
      notifyListeners();
      return null;
    }
    final access = await _ask(target);
    if (_disposed) return null;
    if (access is! TerminalOnHost) {
      refusal = access is TerminalRefused
          ? access.reason
          : '${target.name} offers no terminal.';
      notifyListeners();
      return null;
    }
    final folder = cwd == null || cwd.trim().isEmpty ? null : cwd.trim();
    var group = groups
        .where(
          (each) =>
              each.target.id == targetId &&
              each.cwd == folder &&
              each.shell == shell,
        )
        .firstOrNull;
    if (group == null) {
      final impl = await kit();
      if (_disposed) return null;
      group = TerminalGroup(
        target,
        folder,
        impl.makeWorkspace(host: access.host, cwd: folder, shell: shell, clipboard: const SystemTerminalClipboard()),
        shell: shell,
      );
      group.workspace.addListener(() => _changed(group!));
      groups.add(group);
    }
    if (!group.workspace.openTab()) {
      refusal =
          '${target.name} holds ${TerminalWorkspaceHandle.limit} shells in one folder at most here: close one first.';
      notifyListeners();
      return group;
    }
    refusal = null;
    _shown = group;
    notifyListeners();
    return group;
  }

  void _changed(TerminalGroup group) {
    if (group.workspace.isEmpty && groups.remove(group)) {
      // Not now: the workspace is still telling its listeners.
      scheduleMicrotask(group.workspace.dispose);
    }
    if (!_disposed) notifyListeners();
  }

  /// Ends every shell on [targetId]'s host and forgets what it said: the host was removed from the list, or is listed under
  /// another name now.
  Future<void> closeHost(String targetId) async {
    _access.remove(targetId);
    final gone = [
      for (final group in groups)
        if (group.target.id == targetId) group,
    ];
    groups.removeWhere(gone.contains);
    if (!_disposed) notifyListeners();
    await Future.wait([for (final group in gone) group.workspace.release()]);
  }

  /// Ends every shell: the app is closing.
  Future<void> release() => Future.wait([
    for (final group in [...groups]) group.workspace.release(),
  ]);

  /// Every notifier the index and the main view draw from.
  Listenable get changes => Listenable.merge([
    this,
    for (final group in groups) group.workspace.changes,
  ]);

  @override
  void dispose() {
    _disposed = true;
    unawaited(release());
    super.dispose();
  }
}

