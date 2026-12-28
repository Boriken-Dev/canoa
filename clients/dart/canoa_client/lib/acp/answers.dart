/// Who answered a permission request: what a client says of its own answer, and what the host records and tells every client.
library;

/// The `_meta` key, `true` in the answer to `initialize`, of a host that reads [answerClaimKey]: with no such host, an
/// answer goes to the agent with nothing added.
const String answersReadKey = 'dev.boriken.canoa/answers';

/// The `_meta` key of a response in which a client says how it answered.
const String answerClaimKey = 'dev.boriken.canoa/answer';

/// What the host tells every client of a session of who answered a request.
const String answeredMethod = '_dev.boriken.canoa/answered';

/// The `_meta` key that holds the host's record on an answer and on its line in the history.
const String answeredKey = 'dev.boriken.canoa/answered';

/// Where the answers this program gives come from: the program sets it as it starts, and nothing is said until it does.
AnswerDevice? answerDevice;

/// Where an answer comes from.
final class AnswerDevice {
  const AnswerDevice(this.kind, [this.name]);

  /// `app`, `browser`, `phone` or `extension`.
  final String kind;

  /// The browser's name, in a browser.
  final String? name;

  @override
  bool operator ==(Object other) => other is AnswerDevice && other.kind == kind && other.name == name;

  @override
  int get hashCode => Object.hash(kind, name);
}

/// Who answered one request, what, and when.
final class AnswerRecord {
  const AnswerRecord({required this.how, required this.via, this.device, this.name, this.rule, this.then, this.kind, this.optionId, this.cancelled = false, this.at});

  /// `person`, `rule`, `bypass`, `profile` (an overlay's hook), `approver`, or `timeout` (nobody answered in time).
  final String how;

  /// How the answerer reached the host: `app`, `extension`, `page`, `device` or `host`.
  final String via;

  /// `app`, `browser`, `phone` or `extension`, when the client said.
  final String? device;

  /// The browser's, the approver's or the overlay's name.
  final String? name;

  /// What the rule that answered is kept for.
  final String? rule;

  /// What the person did with a refusal: `stop` or `message`.
  final String? then;

  /// The kind of the option chosen (`allow_once`, `reject_once`, ...), when the host saw the options.
  final String? kind;

  /// The option chosen; null when the request was cancelled.
  final String? optionId;
  final bool cancelled;

  /// When the host saw the answer.
  final DateTime? at;

  static String? _word(Object? value) => value is String && value.isNotEmpty ? value : null;

  /// The record [params] of [answeredMethod] holds, or null for what cannot be read.
  static AnswerRecord? parse(Map<Object?, Object?> params) {
    final answered = params['answered'];
    final outcome = params['outcome'];
    if (answered is! Map || outcome is! Map) return null;
    final how = _word(answered['how']), via = _word(answered['via']);
    if (how == null || via == null) return null;
    final at = _word(params['at']);
    return AnswerRecord(
      how: how,
      via: via,
      device: _word(answered['device']),
      name: _word(answered['name']),
      rule: _word(answered['rule']),
      then: _word(answered['then']),
      kind: _word(answered['kind']),
      optionId: _word(outcome['optionId']),
      cancelled: outcome['outcome'] == 'cancelled',
      at: at == null ? null : DateTime.tryParse(at),
    );
  }

  @override
  bool operator ==(Object other) =>
      other is AnswerRecord &&
      other.how == how &&
      other.via == via &&
      other.device == device &&
      other.name == name &&
      other.rule == rule &&
      other.then == then &&
      other.kind == kind &&
      other.optionId == optionId &&
      other.cancelled == cancelled &&
      other.at == at;

  @override
  int get hashCode => Object.hash(how, via, device, name, rule, then, kind, optionId, cancelled, at);
}
