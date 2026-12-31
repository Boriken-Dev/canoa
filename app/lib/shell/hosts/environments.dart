/// The environments of the host: the places an agent works, which need not be the computer the host runs on. Each is a provider of the
/// host's `environment` kind and its settings, written as `[host.environments.NAME]`, and the host lists them, says what each offers
/// and whether it answers, is waiting for its operator to approve this host, or is down (`environments/list`), and offers the kinds a
/// library adds, each with the form its provider describes (`environments/offers`).
library;

import 'package:flutter/foundation.dart';

import '../../desktop/control_client.dart' show hostWords, linkEnded;

/// The `_meta` of `initialize` that says where a connection's sessions work: `{"run": NAME}` starts the agent in the environment.
const environmentsMeta = 'dev.boriken.canoa/environments';

/// What the app asks the host with: the `environments/*` methods.
typedef EnvironmentsCall = Future<Object?> Function(String method, Map<String, Object?> params);

Map<String, Object?> _map(Object? value) => value is Map ? value.cast<String, Object?>() : const {};
List<String> _names(Object? value) => value is List ? [for (final each in value) '$each'] : const [];

/// Whether an environment can be used now.
enum EnvironmentState {
  /// It answers.
  ready,

  /// It answers and waits for someone to approve this host there; its detail says how.
  waiting,

  /// It cannot be reached; its detail says why.
  down;

  static EnvironmentState read(Object? value) => switch (value) {
    'ready' => ready,
    'waiting' => waiting,
    _ => down,
  };
}

/// What whoever runs a waiting environment does there to approve this host: the id it knows this host by, what is asked of it, and
/// the command that approves it.
final class EnvironmentApproval {
  const EnvironmentApproval({required this.client, required this.allow, required this.command});

  static EnvironmentApproval? read(Object? raw) {
    final map = _map(raw);
    final client = map['client'];
    final command = map['command'];
    if (client is! String || command is! String) return null;
    return EnvironmentApproval(client: client, allow: _names(map['allow']), command: command);
  }

  /// The id the environment knows this host by.
  final String client;

  /// What the host needs the environment to allow it, by the environment's own names.
  final List<String> allow;

  /// The command, run on the environment's machine by whoever runs it.
  final String command;
}

/// One environment as `environments/list` says it.
final class EnvironmentRow {
  const EnvironmentRow({
    required this.name,
    required this.kind,
    required this.title,
    required this.state,
    required this.detail,
    required this.here,
    required this.local,
    required this.os,
    required this.arch,
    required this.offers,
    required this.settings,
    required this.agents,
    this.active = true,
    this.approval,
  });

  static EnvironmentRow? read(Object? raw) {
    final map = _map(raw);
    final name = map['name'];
    if (name is! String) return null;
    return EnvironmentRow(
      name: name,
      kind: '${map['kind'] ?? ''}',
      title: map['title'] is String && (map['title'] as String).isNotEmpty ? map['title'] as String : name,
      state: EnvironmentState.read(map['state']),
      detail: map['detail'] is String ? map['detail'] as String : null,
      here: map['here'] == true,
      local: map['local'] == true,
      os: '${map['os'] ?? ''}',
      arch: '${map['arch'] ?? ''}',
      offers: _names(map['offers']),
      settings: map['settings'] is Map ? _map(map['settings']) : null,
      agents: _names(map['agents']),
      active: map['active'] != false,
      approval: EnvironmentApproval.read(map['approval']),
    );
  }

  final String name;

  /// The id of the provider that makes it.
  final String kind;

  /// What it calls itself.
  final String title;
  final EnvironmentState state;

  /// For one that waits or is down: what to do or what failed, in the host's words.
  final String? detail;

  /// This computer, which every host has.
  final bool here;

  /// It shares the host's files and paths.
  final bool local;
  final String os;
  final String arch;

  /// What it offers: `exec`, `terminal`, `fs.read`, `fs.write`, `fs.list`, then the names of its own capabilities.
  final List<String> offers;

  /// The keys of its table other than `kind`; null for `here`.
  final Map<String, Object?>? settings;

  /// The agent entries that run in it.
  final List<String> agents;

  /// The host serves it now; one written since is served once the host starts again.
  final bool active;

  /// For one that waits: the id and the command that approve this host there, when the environment can say them.
  final EnvironmentApproval? approval;

  bool get canOpenShell => state == EnvironmentState.ready && offers.contains('terminal');
}

/// One kind of environment a library offers, as `environments/offers` says it.
final class EnvironmentKind {
  const EnvironmentKind({required this.kind, required this.title, required this.origin, required this.schema, required this.form});

  static EnvironmentKind? read(Object? raw) {
    final map = _map(raw);
    final kind = map['kind'];
    if (kind is! String) return null;
    return EnvironmentKind(
      kind: kind,
      title: map['title'] is String && (map['title'] as String).isNotEmpty ? map['title'] as String : kind,
      origin: '${map['origin'] ?? ''}',
      schema: _map(map['schema']),
      form: _map(map['form']),
    );
  }

  final String kind;
  final String title;
  final String origin;
  final Map<String, Object?> schema;
  final Map<String, Object?> form;
}

/// The host's environments, read and changed over the control channel.
class HostEnvironments extends ChangeNotifier {
  HostEnvironments(this._call);

  final EnvironmentsCall _call;
  List<EnvironmentRow> rows = const [];
  List<EnvironmentKind> kinds = const [];
  bool loaded = false;

  /// Why the last read failed, in the host's words.
  String? problem;

  /// Asks each environment what it is and whether it answers, and which kinds the host can make one of. An environment that dials
  /// on first use is dialled by this, which is the point: the person sees whether it is reachable.
  Future<void> refresh() async {
    try {
      final listed = _map(await _call('environments/list', const {}));
      final offered = _map(await _call('environments/offers', const {}));
      rows = [for (final each in listed['environments'] as List<Object?>? ?? const []) ?EnvironmentRow.read(each)];
      kinds = [for (final each in offered['offers'] as List<Object?>? ?? const []) ?EnvironmentKind.read(each)];
      problem = null;
    } on Object catch (error) {
      if (!linkEnded(error)) problem = hostWords(error);
    }
    loaded = true;
    notifyListeners();
  }

  EnvironmentRow? named(String name) => rows.where((each) => each.name == name).firstOrNull;

  /// Makes or changes an environment; the host refuses settings its provider finds wrong, saying why. The host reads its
  /// environments when it starts: the list shows it at once, as one the host does not serve yet.
  Future<void> save(String name, String kind, Map<String, Object?> settings) async {
    await _call('environments/set', {'name': name, 'kind': kind, 'settings': settings});
    await refresh();
  }

  Future<void> remove(String name) async {
    await _call('environments/remove', {'name': name});
    await refresh();
  }
}
