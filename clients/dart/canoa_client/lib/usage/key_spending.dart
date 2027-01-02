/// What went through the host on an API key in one window: the cost the turns reported, and the tokens of the turns that
/// reported no price. A member is null when there is none of it.
final class SpendingPeriod {
  const SpendingPeriod({this.costMicroUsd, this.unpricedTokens});

  static SpendingPeriod _parse(Object? json) {
    int? whole(String name) {
      final value = json is Map ? json[name] : null;
      return value is int && value >= 0 ? value : null;
    }

    return SpendingPeriod(costMicroUsd: whole('cost_micro_usd'), unpricedTokens: whole('unpriced_tokens'));
  }

  /// In millionths of a US dollar.
  final int? costMicroUsd;
  final int? unpricedTokens;

  bool get isEmpty => costMicroUsd == null && unpricedTokens == null;

  SpendingPeriod plus(SpendingPeriod other) {
    int? add(int? a, int? b) => a == null && b == null ? null : (a ?? 0) + (b ?? 0);
    return SpendingPeriod(costMicroUsd: add(costMicroUsd, other.costMicroUsd), unpricedTokens: add(unpricedTokens, other.unpricedTokens));
  }
}

/// The `through_canoa` member of a `usage/read` row, which the host sends for a key that reports no allowance window. It counts
/// only what went through that host: the key may be used elsewhere.
final class KeySpending {
  const KeySpending({this.today = const SpendingPeriod(), this.last30Days = const SpendingPeriod()});

  /// Null when [json] is not one, which is a row that has none.
  static KeySpending? parse(Object? json) =>
      json is Map ? KeySpending(today: SpendingPeriod._parse(json['today_utc']), last30Days: SpendingPeriod._parse(json['last_30_days'])) : null;

  /// Since midnight UTC.
  final SpendingPeriod today;
  final SpendingPeriod last30Days;

  bool get isEmpty => today.isEmpty && last30Days.isEmpty;

  KeySpending plus(KeySpending other) => KeySpending(today: today.plus(other.today), last30Days: last30Days.plus(other.last30Days));
}
