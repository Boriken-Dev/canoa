/// Plain models and helpers for `[host.usage.limits]` (`limits/state`, `limits/allow`), without Flutter.
library;

/// Where a limit stands, as the host reads it.
enum LimitState { ok, warn, stop, unmeasured }

/// Whose use a limit counts.
enum LimitScope { all, account, profile }

/// What a limit counts.
enum LimitKind { bucket, usd, tokens }

/// One limit as `limits/state` lists it: what it counts, how much of it is used and in which state.
final class LimitRow {
  const LimitRow({
    required this.name,
    required this.scope,
    this.scopeName,
    required this.kind,
    this.used,
    this.limit,
    this.permille,
    this.bucket,
    required this.state,
    required this.warnPermille,
    this.stopPermille,
    this.windowStart,
    this.resetsAt,
    this.why,
  });

  factory LimitRow.fromJson(Map<Object?, Object?> raw) {
    final figure = raw['figure'] is Map ? (raw['figure'] as Map).cast<Object?, Object?>() : const <Object?, Object?>{};
    final window = raw['window'] is Map ? (raw['window'] as Map).cast<Object?, Object?>() : const <Object?, Object?>{};
    int? whole(Object? value) => value is num ? value.toInt() : null;
    return LimitRow(
      name: '${raw['name']}',
      scope: switch (raw['scope']) {
        'account' => LimitScope.account,
        'profile' => LimitScope.profile,
        _ => LimitScope.all,
      },
      scopeName: raw['name_of_scope'] as String?,
      kind: switch (figure['kind']) {
        'usd' => LimitKind.usd,
        'tokens' => LimitKind.tokens,
        _ => LimitKind.bucket,
      },
      used: whole(figure['used']),
      limit: whole(figure['limit']),
      permille: whole(figure['permille']),
      bucket: figure['bucket'] as String?,
      state: switch (raw['state']) {
        'warn' => LimitState.warn,
        'stop' => LimitState.stop,
        'unmeasured' => LimitState.unmeasured,
        _ => LimitState.ok,
      },
      warnPermille: whole(raw['warn_permille']) ?? 800,
      stopPermille: whole(raw['stop_permille']),
      windowStart: whole(window['start']),
      resetsAt: whole(window['resets_at']),
      why: raw['why'] as String?,
    );
  }

  final String name;
  final LimitScope scope;
  final String? scopeName;
  final LimitKind kind;

  /// Millionths of a dollar for [LimitKind.usd], tokens for [LimitKind.tokens], else what the bucket counts.
  final int? used;
  final int? limit;
  final int? permille;

  /// The bucket that decided, for a limit that counts one.
  final String? bucket;
  final LimitState state;
  final int warnPermille;
  final int? stopPermille;
  final int? windowStart;
  final int? resetsAt;

  /// Why the host cannot measure it.
  final String? why;
}

/// What a client asks the host with: `limits/state` and `limits/allow`.
typedef LimitsCall = Future<Object?> Function(String method, Map<String, Object?> params);

/// What a conversation asks of the host's limits when a turn is refused: what each says now, and one turn let through.
abstract interface class LimitsLink {
  /// `limits/state`: every limit as the host reads it now.
  Future<List<LimitRow>> state();

  /// `limits/allow`: lets one turn through the stop of [name], [session]'s next or any. Null when the host took it, else its words.
  Future<String?> allow(String name, {String? session});
}

/// The limits link of whichever host holds the grant now: none reads no limit and lets nothing through.
final class LimitsOf implements LimitsLink {
  LimitsOf(this._held);

  final LimitsLink? Function() _held;

  @override
  Future<List<LimitRow>> state() async => await _held()?.state() ?? const [];

  @override
  Future<String?> allow(String name, {String? session}) async {
    final held = _held();
    return held == null ? 'This key may not change the limits.' : held.allow(name, session: session);
  }
}

/// The entry `[host.usage.limits.NAME]` a form's choices make.
Map<String, Object?> limitEntry({
  required LimitScope scope,
  String? scopeName,
  required LimitKind kind,
  required String figure,
  String? window,
  int? warn,
  int? stop,
}) {
  final amount = kind == LimitKind.bucket ? null : num.tryParse(figure.trim());
  return {
    if (scope == LimitScope.account && scopeName != null && scopeName.isNotEmpty) 'account': scopeName,
    if (scope == LimitScope.profile && scopeName != null && scopeName.isNotEmpty) 'profile': scopeName,
    if (kind == LimitKind.bucket) 'bucket': figure.trim(),
    if (kind == LimitKind.usd) 'usd': amount,
    if (kind == LimitKind.tokens) 'tokens': amount?.toInt(),
    if (kind != LimitKind.bucket && window != null) 'window': window,
    'warn_permille': ?warn,
    'stop_permille': ?stop,
  };
}

/// The form values an own entry holds, to edit it.
({LimitScope scope, String scopeName, LimitKind kind, String figure, String window, int? warn, int? stop}) readEntry(Map<String, Object?> held) {
  final scope = held['account'] != null
      ? LimitScope.account
      : held['profile'] != null
      ? LimitScope.profile
      : LimitScope.all;
  final kind = held['usd'] != null
      ? LimitKind.usd
      : held['tokens'] != null
      ? LimitKind.tokens
      : LimitKind.bucket;
  int? whole(Object? value) => value is num ? value.toInt() : null;
  return (
    scope: scope,
    scopeName: '${held['account'] ?? held['profile'] ?? ''}',
    kind: kind,
    figure: '${held['usd'] ?? held['tokens'] ?? held['bucket'] ?? ''}',
    window: '${held['window'] ?? 'week'}',
    warn: whole(held['warn_permille']),
    stop: whole(held['stop_permille']),
  );
}
