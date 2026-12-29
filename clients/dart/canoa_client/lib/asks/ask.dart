/// What the host's `asks` service says of one ask: a question, a to-do or something to look over that an agent left for the person
/// while it went on working.
///
/// The title, the details, the choices, [Ask.meanwhile], [Ask.neededBy], [Ask.references], [Ask.reason] and every line of the thread
/// whose writer is the agent are the agent's words: untrusted text, which a program shows as such.
library;

enum AskKind { question, todo, review }

enum AskState {
  open,

  /// The person answered and the agent has not been told.
  answered,

  /// The agent was given the answer.
  delivered,

  /// The agent no longer needs it.
  withdrawn,

  /// The person told the agent to decide for itself.
  dismissed,
}

/// Which list an ask is read in.
enum AskGroup {
  open,
  answered,

  /// Delivered, withdrawn or dismissed: nothing more is asked of anyone.
  settled,
}

/// How the person's last word stands with the agent.
enum AskDelivery { nothing, waiting, sending, notConfirmed, given }

/// Why the host has not handed the person's word to the agent in a turn of its own, where a program says it in its own words.
enum AskHold {
  /// The host is set to start no turns.
  off,

  /// The agent can be handed no turn: its session ends with its connection.
  noAgent,

  /// The session is not kept, so it can be handed no turn.
  unkept,

  /// The conversation is closed.
  closed,

  /// A permission question waits in the conversation.
  permission,

  /// The person's own messages are queued.
  queued,
}

enum AskAuthor { agent, person }

final class AskChoice {
  const AskChoice({required this.id, required this.label, this.detail, this.recommended = false});

  /// The position it was offered at, which an answer names it by.
  final String id;
  final String label;
  final String? detail;
  final bool recommended;

  static AskChoice? parse(Object? data) {
    if (data is! Map) return null;
    final id = data['id'], label = data['label'];
    if (id is! String || label is! String) return null;
    return AskChoice(id: id, label: label, detail: _text(data['detail']), recommended: data['recommended'] == true);
  }

  @override
  bool operator ==(Object other) => other is AskChoice && other.id == id && other.label == label && other.detail == detail && other.recommended == recommended;

  @override
  int get hashCode => Object.hash(id, label, detail, recommended);
}

/// What the person answered.
final class AskAnswer {
  const AskAnswer({required this.at, this.choices = const [], this.text});

  final DateTime at;

  /// The ids of the choices picked.
  final List<String> choices;
  final String? text;

  static AskAnswer? parse(Object? data) {
    if (data is! Map) return null;
    final at = _time(data['at_ms']);
    if (at == null) return null;
    return AskAnswer(at: at, choices: _texts(data['choices']), text: _text(data['text']));
  }
}

/// A line said about an ask after it was made.
final class AskLine {
  const AskLine({required this.at, required this.by, required this.text});

  final DateTime at;
  final AskAuthor by;
  final String text;

  static AskLine? parse(Object? data) {
    if (data is! Map) return null;
    final at = _time(data['at_ms']), text = data['text'];
    final by = _named(AskAuthor.values, data['by']);
    if (at == null || by == null || text is! String) return null;
    return AskLine(at: at, by: by, text: text);
  }
}

final class Ask {
  const Ask({
    required this.id,
    required this.title,
    required this.state,
    required this.revision,
    required this.created,
    required this.updated,
    this.details = '',
    this.kind = AskKind.question,
    this.choices = const [],
    this.multiple = false,
    this.meanwhile,
    this.neededBy,
    this.references = const [],
    this.session = '',
    this.workspace = '',
    this.laterUntil,
    this.answer,
    this.thread = const [],
    int? threadCount,
    this.reason,
    this.waiting = false,
    this.told,
    this.agent,
    this.delivery = AskDelivery.nothing,
    this.held,
    this.hold,
  }) : _threadCount = threadCount;

  /// `a` and a number, never given twice.
  final String id;
  final String title;

  /// Everything needed to decide, as Markdown.
  final String details;
  final AskKind kind;
  final AskState state;
  final List<AskChoice> choices;

  /// Whether more than one choice may be picked.
  final bool multiple;

  /// What the agent assumed and goes on with.
  final String? meanwhile;

  /// When it is needed, in the agent's words.
  final String? neededBy;

  /// Files, addresses and names it concerns.
  final List<String> references;

  /// The session that last made or changed it, which an answer is given to.
  final String session;

  /// The folder of that session as the host spells it (`/` between parts, lower case where the system ignores case), or empty.
  final String workspace;

  /// When the person asked to see it again.
  final DateTime? laterUntil;
  final DateTime created;
  final DateTime updated;

  /// Grows with every change, delivery included. A change names the one it read.
  final int revision;
  final AskAnswer? answer;
  final List<AskLine> thread;
  final int? _threadCount;

  /// How many follow-ups it has: `asks/list` counts them and leaves [thread] empty, which `asks/read` fills.
  int get threadCount => _threadCount ?? thread.length;

  /// Why the agent withdrew it.
  final String? reason;

  /// Whether the person said something the agent has not been given.
  final bool waiting;

  /// When the agent was given the person's last word.
  final DateTime? told;

  /// The host's name for the agent the session runs on.
  final String? agent;
  final AskDelivery delivery;

  /// Why the host waits, in the words and language of the host.
  final String? held;

  /// The same, when it is one of the reasons a program words itself.
  final AskHold? hold;

  AskGroup get group => switch (state) {
    AskState.open => AskGroup.open,
    AskState.answered => AskGroup.answered,
    AskState.delivered || AskState.withdrawn || AskState.dismissed => AskGroup.settled,
  };

  /// Whether it is put off to a time after [now].
  bool later(DateTime now) => state == AskState.open && (laterUntil?.isAfter(now) ?? false);

  /// Whether it waits for the person at [now].
  bool due(DateTime now) => state == AskState.open && !later(now);

  /// The choices the person picked, in the order they were offered.
  List<AskChoice> get picked {
    final ids = answer?.choices.toSet() ?? const <String>{};
    return [for (final each in choices) if (ids.contains(each.id)) each];
  }

  /// The ask in [data], or null when it is not one this program can read.
  static Ask? parse(Object? data) {
    if (data is! Map) return null;
    final id = data['id'], title = data['title'], revision = data['revision'];
    final state = _named(AskState.values, data['state']);
    final created = _time(data['created_ms']), updated = _time(data['updated_ms']);
    if (id is! String || title is! String || revision is! int || state == null || created == null || updated == null) return null;
    return Ask(
      id: id,
      title: title,
      state: state,
      revision: revision,
      created: created,
      updated: updated,
      details: _text(data['details']) ?? '',
      kind: _named(AskKind.values, data['kind']) ?? AskKind.question,
      choices: [for (final each in _list(data['choices'])) ?AskChoice.parse(each)],
      multiple: data['multiple'] == true,
      meanwhile: _text(data['meanwhile']),
      neededBy: _text(data['needed_by']),
      references: _texts(data['references']),
      session: _text(data['session']) ?? '',
      workspace: _text(data['workspace']) ?? '',
      laterUntil: _time(data['later_until_ms']),
      answer: AskAnswer.parse(data['answer']),
      thread: [for (final each in _list(data['thread'])) ?AskLine.parse(each)],
      threadCount: data['thread_count'] is int ? data['thread_count'] as int : null,
      reason: _text(data['reason']),
      waiting: data['waiting'] == true,
      told: _time(data['told_ms']),
      agent: _text(data['agent']),
      delivery: _named(AskDelivery.values, data['delivery']) ?? AskDelivery.nothing,
      held: _text(data['held']),
      hold: _named(AskHold.values, data['held_code']),
    );
  }
}

/// How many asks of the host's stand in each state.
final class AskCounts {
  const AskCounts({this.open = 0, this.answered = 0, this.delivered = 0, this.withdrawn = 0, this.dismissed = 0});

  final int open, answered, delivered, withdrawn, dismissed;

  static AskCounts parse(Object? data) {
    int of(String name) => data is Map && data[name] is int ? data[name] as int : 0;
    return AskCounts(open: of('open'), answered: of('answered'), delivered: of('delivered'), withdrawn: of('withdrawn'), dismissed: of('dismissed'));
  }
}

/// What `asks/changed` says: what moved, never the data.
final class AskChange {
  const AskChange({required this.id, required this.revision});

  final String id;
  final int revision;

  static AskChange? parse(Object? data) {
    if (data is! Map) return null;
    final id = data['id'], revision = data['revision'];
    return id is String && revision is int ? AskChange(id: id, revision: revision) : null;
  }
}

/// The member of a turn's text block by which the host says what it carries.
const askTurnMeta = 'dev.boriken.canoa/turn';

/// The text and the asks of a `session/update` that is a turn of the host's carrying the person's answers, or null for any other.
(String, List<String>)? askTurnOf(Map<String, Object?> update) {
  if (update['sessionUpdate'] != 'user_message_chunk') return null;
  final content = update['content'];
  if (content is! Map || content['_meta'] is! Map) return null;
  final turn = (content['_meta'] as Map)[askTurnMeta];
  final text = content['text'];
  if (turn is! Map || turn['service'] != 'asks' || text is! String) return null;
  final refs = _texts(turn['refs']);
  return refs.isEmpty ? null : (text, refs);
}

/// The text and the asks of one of the prompts `history/export` names in `turns` as the host's own, or null for any other.
(String, List<String>)? askTurnNamed(Object? turn) {
  if (turn is! Map || turn['service'] != 'asks' || turn['text'] is! String) return null;
  final refs = _texts(turn['refs']);
  return refs.isEmpty ? null : (turn['text'] as String, refs);
}

/// What [turn]'s text says of each of the asks [refs]: the line naming it and what follows until the next, in the order sent. Null
/// for an ask the text names on no line of its own.
Map<String, String?> askTurnBlocks(String turn, List<String> refs) {
  final lines = turn.split('\n');
  final starts = <int, String>{
    for (final (at, line) in lines.indexed)
      for (final ref in refs)
        if (line.startsWith('$ref "')) at: ref,
  };
  final order = starts.keys.toList()..sort();
  final blocks = <String, String?>{for (final ref in refs) ref: null};
  for (final (place, at) in order.indexed) {
    final end = place + 1 < order.length ? order[place + 1] : lines.length;
    blocks[starts[at]!] ??= lines.sublist(at, end).join('\n').trimRight();
  }
  return blocks;
}

/// The value of [values] the host names [name], in its `snake_case`.
T? _named<T extends Enum>(List<T> values, Object? name) {
  if (name is! String) return null;
  for (final each in values) {
    if (each.name.replaceAllMapped(RegExp('[A-Z]'), (m) => '_${m[0]!.toLowerCase()}') == name) return each;
  }
  return null;
}

String? _text(Object? value) => value is String ? value : null;

List<Object?> _list(Object? value) => value is List ? value : const [];

List<String> _texts(Object? value) => [for (final each in _list(value)) if (each is String) each];

DateTime? _time(Object? ms) => ms is int ? DateTime.fromMillisecondsSinceEpoch(ms) : null;
