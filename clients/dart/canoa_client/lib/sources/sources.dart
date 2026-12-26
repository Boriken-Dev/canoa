import '../acp/agent_commands.dart' show AgentCommand;
import '../brand.dart';
import '../control/host_listening.dart';

/// One way to run an agent, as Settings lists it and the new-session picker offers it: an agent entry of the `canoa` this app
/// runs, which is one of the host's own sources (a built-in one, or a command of canoa.cfg's `[agents.NAME]`), or an entry
/// canoa.cfg's `[host]` names.
final class AgentSource {
  const AgentSource.hosted(String this.hostEntry, {this.harness, this.title, this.local = false, this.host, this.missing = const []});

  /// The saved connection whose host serves the entry; null for this app's own host. Two hosts may serve entries of one name.
  final String? host;

  /// The name of the agent entry the host serves.
  final String? hostEntry;

  String get label => hostEntry!;

  /// The provider id of a hosted `harness` entry; null for any other entry.
  final String? harness;

  /// A hosted entry's `title` in canoa.cfg.
  final String? title;

  /// Whether it is one of the host's own sources (Claude, Codex, ...), reached through the in-process link and not an address.
  final bool local;

  /// The programs this entry's host did not find.
  final List<String> missing;

  /// What a person is shown: a hosted entry's title, else its name. [label] stays the identity, which sessions remember.
  String get displayName => title ?? label;

  @override
  bool operator ==(Object other) => other is AgentSource && other.label == label && other.host == host;

  @override
  int get hashCode => Object.hash(label, host);
}

/// The sources the host lists: each agent entry it is serving, in its order. An entry added to canoa.cfg, a harness entry
/// naming any provider included, is a source here as soon as the host serves it, with nothing for the app to know of it.
List<AgentSource> hostedSources(Iterable<HostListening> serving) => [
  for (final entry in serving)
    if (entry.kind == 'agent') AgentSource.hosted(entry.name, harness: entry.harness, title: entry.title, local: entry.local, missing: entry.missing),
];

/// Whether the entry and its Store check name any missing programs.
bool sourceInstalled(AgentSource source, Map<AgentSource, SourceCheck> checks) {
  final check = checks[source];
  return source.missing.isEmpty && (check == null || check.problem != null || check.missing.isEmpty);
}

/// Where a source stands, in the four ways a person tells apart.
enum SourceState {
  /// Its lookup has not answered yet.
  notChecked,

  /// It runs: the host found what it needs, at a place the Store does not manage (a program on PATH, a file named in the entry).
  runnable,

  /// It runs from the host's own copy, which the Store installs and updates.
  storeManaged,

  /// Something it needs is not there, or it cannot be reached.
  missing,
}

/// What a source needs and whether it is here: each program it runs or requires, found or not.
final class SourceCheck {
  const SourceCheck({
    this.found = const {},
    this.missing = const [],
    this.problem,
    this.store,
    this.title,
    this.version,
    this.latest,
    this.updateAvailable = false,
    this.updateNote,
    this.managed = false,
  });

  /// A source whose program the Store's extension reports: [store] is that extension's id, [title] its program's name for
  /// people. A program the extension did not find is [missing] by that name; one it found is [found] at its path, with the
  /// [version] it read and the [latest] the publisher says, when the person's page has asked.
  factory SourceCheck.fromStore({
    required String store,
    required String title,
    required bool installed,
    String? path,
    String? version,
    String? latest,
    bool updateAvailable = false,
    String? updateNote,
    String? problem,
    bool managed = false,
  }) => SourceCheck(
    found: {if (installed) title: ?path},
    missing: [if (!installed) title],
    problem: problem,
    store: store,
    title: title,
    version: version,
    latest: latest,
    updateAvailable: updateAvailable,
    updateNote: updateNote,
    managed: managed,
  );

  /// The Store extension that reports this source's program; null where none does.
  final String? store;

  /// That program's name, as its extension gives it.
  final String? title;

  /// The version the extension found.
  final String? version;

  /// The newest version the publisher says, when it was asked.
  final String? latest;

  /// Whether [latest] is newer than [version].
  final bool updateAvailable;

  /// Who updates the copy found, when the Store cannot (the program's own command, or why not).
  final String? updateNote;

  /// Whether the copy it runs is the host's own, installed and updated by the Store.
  final bool managed;

  /// Each program found, with the path it was found at.
  final Map<String, String> found;

  /// The programs not found.
  final List<String> missing;

  /// Why a source that runs no program here cannot be used now, such as a hosted entry the host is not serving.
  final String? problem;

  bool get ready => missing.isEmpty && problem == null;

  /// Where the source stands, given whether its lookup has answered: [check] is null until it has.
  static SourceState stateOf(SourceCheck? check) {
    if (check == null) return SourceState.notChecked;
    if (!check.ready) return SourceState.missing;
    return check.managed ? SourceState.storeManaged : SourceState.runnable;
  }

  /// What is missing and how to put it right, in a person's words; null when nothing is.
  String? describe(String label, {List<String> needs = const []}) {
    if (problem != null) return problem;
    if (missing.isEmpty) return null;
    if (store != null) return '${title ?? label} is not installed. Install it in Settings, under Sources, or in the Store.';
    final found = [for (final MapEntry(:key, :value) in this.found.entries) 'found $key at $value'];
    return '$label needs ${_and(needs.isEmpty ? [...this.found.keys, ...missing] : needs)} on PATH: '
        '${[...found, '${_and(missing)} ${missing.length == 1 ? 'was' : 'were'} not found'].join('; ')}. '
        'Install what is missing, or start ${Brand.name} where PATH finds it.';
  }

  static String _and(List<String> words) =>
      words.length < 2 ? words.join() : '${words.sublist(0, words.length - 1).join(', ')} and ${words.last}';
}

/// What the session list keeps a source's memory under: its label, which the host keeps unique among its entries, and for an entry of
/// a saved connection's host that connection's name after an @.
String sourceKey(AgentSource source) => source.host == null ? source.label : '${source.label}@${source.host}';

/// The rows of the Sources list, each endpoint once. An endpoint is a host and an entry name, and the host keeps entry names unique,
/// so one named by a preset, by the person's own `[agents.NAME]` commands and by the host's list of served entries is one row: the
/// preset first (it knows the agent's mark and program), then the own command, then the host's entry.
({List<AgentSource> presets, List<AgentCommand> agents, List<String> hosted}) reconcileRows({
  required Iterable<AgentSource> presets,
  required Iterable<AgentCommand> agents,
  required Iterable<String> hosted,
}) {
  final seen = <String>{};
  return (
    presets: [for (final preset in presets) if (seen.add(preset.label)) preset],
    agents: [for (final agent in agents) if (seen.add(agent.label)) agent],
    hosted: [for (final name in hosted) if (seen.add(name)) name],
  );
}
