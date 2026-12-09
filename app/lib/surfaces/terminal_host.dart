import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart' show VoidCallback;

import '../desktop/control_client.dart';
import '../desktop/host_control.dart';
import '../settings/shell_settings.dart' show HostShell;

/// A shell on a host, as the Terminal surface drives it. What it prints arrives on [output] as bytes; what the person types goes
/// through [write].
abstract interface class RemoteTerminal {
  /// The program the host started and the folder it started in.
  String get shell;
  String get folder;

  /// What the shell prints, in order, from the first byte. Single-subscription: it holds what came before anyone listened.
  Stream<List<int>> get output;

  /// Completes with the shell's exit status when it ends, or null when the link to the host ended first.
  Future<int?> get exited;

  /// Types [text] into the shell. Writes reach it in the order they were made.
  Future<void> write(String text);

  Future<void> resize(int cols, int rows);

  /// Ends the shell and what it started.
  Future<void> close();
}

/// Where shells are opened: a host's own terminal, or a stand-in in a test.
abstract interface class TerminalHost {
  /// Starts a shell [cols] by [rows] cells in [cwd] (the host's default when null), running [shell], the id of one [shells] lists
  /// (the host's own choice when null). Throws [ControlFailed] with the host's own words when it refuses.
  Future<RemoteTerminal> open({String? cwd, String? shell, required int cols, required int rows});

  /// The shells the host found, which a new terminal may name; none when it lists none or may not say.
  Future<List<HostShell>> shells();
}

/// A host's `terminal/*` over its control channel. The shells belong to the link they were opened on and end with it.
final class ControlTerminals implements TerminalHost {
  ControlTerminals(this._control);

  final HostControl _control;
  ControlClient? _routed;
  StreamSubscription<ControlPush>? _routing;
  final _live = <int, _ControlTerminal>{};

  /// What arrived for a shell before its `terminal/open` answer was handled, replayed once it is.
  final _early = <int, List<ControlPush>>{};

  /// The most pushes held for one shell not yet known; the host sends nothing before it has answered, so this is slack.
  static const earlyLimit = 256;

  @override
  Future<List<HostShell>> shells() async {
    try {
      final answer = await (await _control.ready()).call('shell/list', const {});
      return [if (answer is Map && answer['shells'] is List) for (final each in answer['shells'] as List) ?HostShell.parse(each)];
    } on ControlFailed {
      // A key that may open a terminal but not list what is installed opens the host's own.
      return const [];
    }
  }

  /// The shells of the environment [name], which the host starts through that environment's own spawner: the same channel, the same
  /// pushes, and the environment's own choice of shell.
  TerminalHost inEnvironment(String name) => _InEnvironment(this, name);

  @override
  Future<RemoteTerminal> open({String? cwd, String? shell, required int cols, required int rows, String? environment}) async {
    final client = await _control.ready();
    _route(client);
    final answer = await client.call('terminal/open', {'cols': cols, 'rows': rows, 'cwd': ?cwd, 'shell': ?shell, 'environment': ?environment});
    if (answer is! Map || answer['id'] is! num) throw const ControlFailed(-32603, 'the host did not say which terminal it opened');
    final id = (answer['id'] as num).toInt();
    final made = _ControlTerminal(client, id, '${answer['shell'] ?? ''}', '${answer['cwd'] ?? ''}', () => _live.remove(id));
    _live[id] = made;
    unawaited(client.ended.then((_) => made._ended(null)));
    for (final push in _early.remove(id) ?? const <ControlPush>[]) {
      made._push(push);
    }
    return made;
  }

  void _route(ControlClient client) {
    if (identical(_routed, client)) return;
    unawaited(_routing?.cancel());
    _routed = client;
    _early.clear();
    _routing = client.pushes.listen(_push);
  }

  void _push(ControlPush push) {
    final id = push.params['id'];
    if (id is! num) return;
    final shell = _live[id.toInt()];
    if (shell != null) {
      shell._push(push);
      return;
    }
    final held = _early.putIfAbsent(id.toInt(), () => []);
    if (held.length < earlyLimit) held.add(push);
  }
}

/// A host's terminals, each opened in one environment of it.
final class _InEnvironment implements TerminalHost {
  const _InEnvironment(this._terminals, this._environment);

  final ControlTerminals _terminals;
  final String _environment;

  /// What an environment lists of its shells is not what this computer has: the environment picks its own.
  @override
  Future<List<HostShell>> shells() async => const [];

  @override
  Future<RemoteTerminal> open({String? cwd, String? shell, required int cols, required int rows}) =>
      _terminals.open(cwd: cwd, shell: shell, cols: cols, rows: rows, environment: _environment);
}

final class _ControlTerminal implements RemoteTerminal {
  _ControlTerminal(this._client, this.id, this.shell, this.folder, this._forget);

  final ControlClient _client;
  final int id;
  final VoidCallback _forget;
  final _bytes = StreamController<List<int>>();
  final _exit = Completer<int?>();
  Future<void> _writing = Future.value();
  bool _over = false;

  @override
  final String shell;
  @override
  final String folder;

  @override
  Stream<List<int>> get output => _bytes.stream;

  @override
  Future<int?> get exited => _exit.future;

  void _push(ControlPush push) {
    switch (push.method) {
      case 'terminal/output':
        final data = push.params['data'];
        if (data is String && !_bytes.isClosed) {
          try {
            _bytes.add(base64Decode(data));
          } on FormatException {
            // A chunk that is not base64 is not output.
          }
        }
      case 'terminal/exit':
        _ended((push.params['code'] as num?)?.toInt() ?? 0);
    }
  }

  void _ended(int? code) {
    if (_over) return;
    _over = true;
    if (!_exit.isCompleted) _exit.complete(code);
    unawaited(_bytes.close());
  }

  /// The most raw bytes one `terminal/write` carries.
  static const writeChunk = 16 * 1024;

  @override
  Future<void> write(String text) {
    final bytes = utf8.encode(text);
    final done = _writing.then((_) async {
      if (_over) return;
      for (var at = 0; at < bytes.length; at += writeChunk) {
        final end = at + writeChunk < bytes.length ? at + writeChunk : bytes.length;
        await _client.call('terminal/write', {'id': id, 'data': base64Encode(bytes.sublist(at, end))});
      }
    });
    // A refused write is the caller's to hear; the next one still goes.
    _writing = done.then((_) {}, onError: (Object _) {});
    return done;
  }

  @override
  Future<void> resize(int cols, int rows) async {
    if (_over) return;
    await _client.call('terminal/resize', {'id': id, 'cols': cols, 'rows': rows});
  }

  @override
  Future<void> close() async {
    final was = _over;
    _ended(null);
    _forget();
    if (was || _client.over) return;
    try {
      await _client.call('terminal/close', {'id': id});
    } on Object {
      // Closed or gone: either way the host no longer holds it for this link.
    }
  }
}

/// Where one shell is in its life.
enum PaneState { starting, running, exited, failed }

/// What a conversation's host offers of a shell.
sealed class TerminalAccess {
  const TerminalAccess();
}

/// The host grants this app a terminal: shells open on [host].
final class TerminalOnHost extends TerminalAccess {
  const TerminalOnHost(this.host);

  final TerminalHost host;
}

/// The conversation's agent is reached somewhere that offers no shell; the surface says [reason] and opens none.
final class TerminalRefused extends TerminalAccess {
  const TerminalRefused(this.reason);

  final String reason;
}
