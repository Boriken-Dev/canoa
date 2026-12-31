import 'assistant.dart' show AssistantCall;

/// One memory as `memory/list` and `memory/read` give it.
final class MemoryRecord {
  const MemoryRecord({
    required this.id,
    required this.scope,
    required this.kind,
    required this.title,
    required this.text,
    required this.revision,
    required this.createdMs,
    required this.updatedMs,
    this.summary,
    this.topics = const [],
    this.updatedBy,
    this.exposures = const [],
  });

  final String id, scope, kind, title, text;
  final String? summary, updatedBy;
  final List<String> topics;

  /// 1 for a new memory and one more for each kept change; a change names the revision it read.
  final int revision;

  /// Unix time in milliseconds.
  final int createdMs, updatedMs;

  /// What exposed the session that wrote it, sorted. A memory with any is kept out of the assistant's context until cleared.
  final List<String> exposures;

  bool get exposed => exposures.isNotEmpty;

  /// What the list shows as its heading: the title, else the first line of the text.
  String get heading {
    if (title.trim().isNotEmpty) return title.trim();
    final first = text.trimLeft().split('\n').first.trim();
    return first.isEmpty ? id : first;
  }

  factory MemoryRecord.fromJson(Object? json) {
    final map = _object(json, 'a memory');
    return MemoryRecord(
      id: _text(map, 'id'),
      scope: _text(map, 'scope', ''),
      kind: _text(map, 'kind', ''),
      title: _text(map, 'title', ''),
      summary: _maybe(map, 'summary'),
      topics: _texts(map, 'topics'),
      text: _text(map, 'text', ''),
      revision: _int(map, 'revision'),
      createdMs: _int(map, 'created_ms', 0),
      updatedMs: _int(map, 'updated_ms', 0),
      updatedBy: _maybe(map, 'updated_by'),
      exposures: _texts(map, 'exposures'),
    );
  }
}

/// One prior revision of a memory, as `memory/versions` gives it.
final class MemoryVersion {
  const MemoryVersion({
    required this.revision,
    required this.title,
    required this.text,
    required this.updatedMs,
    this.summary,
    this.topics = const [],
    this.updatedBy,
    this.exposures = const [],
  });

  final int revision, updatedMs;
  final String title, text;
  final String? summary, updatedBy;
  final List<String> topics, exposures;

  bool get exposed => exposures.isNotEmpty;

  factory MemoryVersion.fromJson(Object? json) {
    final map = _object(json, 'a version');
    return MemoryVersion(
      revision: _int(map, 'revision'),
      title: _text(map, 'title', ''),
      summary: _maybe(map, 'summary'),
      topics: _texts(map, 'topics'),
      text: _text(map, 'text', ''),
      updatedMs: _int(map, 'updated_ms', 0),
      updatedBy: _maybe(map, 'updated_by'),
      exposures: _texts(map, 'exposures'),
    );
  }
}

/// What `memory/list` answers.
final class MemoryList {
  const MemoryList({required this.memories, required this.total});

  final List<MemoryRecord> memories;
  final int total;

  factory MemoryList.fromJson(Object? json) {
    final map = _object(json, 'the memories');
    final rows = map['memories'];
    if (rows is! List) throw const FormatException('the host\'s list of memories has no "memories"');
    return MemoryList(memories: [for (final each in rows) MemoryRecord.fromJson(each)], total: _int(map, 'total', rows.length));
  }
}

/// What `memory/versions` answers: the prior revisions kept, newest first as the host sends them.
final class MemoryVersions {
  const MemoryVersions({required this.id, required this.revision, required this.versions});

  final String id;

  /// The memory's current revision.
  final int revision;
  final List<MemoryVersion> versions;

  factory MemoryVersions.fromJson(Object? json) {
    final map = _object(json, 'the versions');
    final rows = map['versions'];
    if (rows is! List) throw const FormatException('the host\'s versions have no "versions"');
    return MemoryVersions(id: _text(map, 'id'), revision: _int(map, 'revision'), versions: [for (final each in rows) MemoryVersion.fromJson(each)]);
  }
}

/// What `memory/forget` and `memory/clear` answer: `forgotten`, or `kept` with the memory's new revision.
final class MemoryOutcome {
  const MemoryOutcome({required this.outcome, required this.id, this.revision});

  final String outcome, id;
  final int? revision;

  factory MemoryOutcome.fromJson(Object? json) {
    final map = _object(json, 'the outcome');
    return MemoryOutcome(outcome: _text(map, 'outcome'), id: _text(map, 'id'), revision: map['revision'] is int ? map['revision'] as int : null);
  }
}

/// The person's memories over the host's control methods. A refusal comes out as the control channel's own exception, and an answer
/// of another shape as a [FormatException].
final class MemoryClient {
  const MemoryClient(this._call, {this.reconnected});

  final AssistantCall _call;

  /// Fires when the link to the host was made again, for a view to read what it shows once more.
  final Stream<void>? reconnected;

  /// Every memory, the newest first; [marked] keeps only the ones that carry an exposure mark.
  Future<MemoryList> list({bool marked = false}) async => MemoryList.fromJson(await _call('memory/list', {if (marked) 'marked': true}));

  /// The memory [id] as it is now.
  Future<MemoryRecord> read(String id) async {
    final map = _object(await _call('memory/read', {'id': id}), 'the memory');
    return MemoryRecord.fromJson(map['memory']);
  }

  /// The prior revisions of [id].
  Future<MemoryVersions> versions(String id) async => MemoryVersions.fromJson(await _call('memory/versions', {'id': id}));

  /// Forgets [id] as of [revision]; a memory changed since is refused.
  Future<MemoryOutcome> forget(String id, int revision) async => MemoryOutcome.fromJson(await _call('memory/forget', {'id': id, 'revision': revision}));

  /// Writes [id] again as the person, which clears its exposure marks.
  Future<MemoryOutcome> clear(String id, int revision) async => MemoryOutcome.fromJson(await _call('memory/clear', {'id': id, 'revision': revision}));
}

Map<String, Object?> _object(Object? json, String what) {
  if (json is Map) return json.cast<String, Object?>();
  throw FormatException('the host\'s answer for $what is not an object');
}

String _text(Map<String, Object?> map, String key, [String? otherwise]) {
  final value = map[key];
  if (value is String) return value;
  if (value == null && otherwise != null) return otherwise;
  throw FormatException('the host\'s "$key" is not text');
}

String? _maybe(Map<String, Object?> map, String key) {
  final value = map[key];
  return value is String && value.isNotEmpty ? value : null;
}

int _int(Map<String, Object?> map, String key, [int? otherwise]) {
  final value = map[key];
  if (value is int) return value;
  if (value == null && otherwise != null) return otherwise;
  throw FormatException('the host\'s "$key" is not a number');
}

List<String> _texts(Map<String, Object?> map, String key) {
  final value = map[key];
  if (value == null) return const [];
  if (value is List && value.every((each) => each is String)) return value.cast<String>();
  throw FormatException('the host\'s "$key" is not a list of text');
}
