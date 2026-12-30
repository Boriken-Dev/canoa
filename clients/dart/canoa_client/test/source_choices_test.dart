import 'dart:convert';

import 'package:canoa_client/sources/source_choices.dart';
import 'package:test/test.dart';

void main() {
  test('parses stale_because, age_seconds, and listed_at and ignores blank model ids', () {
    final choices = SourceChoices.parse(jsonEncode({
      'known': true,
      'stale_because': 'gateway returned HTTP 500',
      'age_seconds': 720,
      'listed_at': 1700000000,
      'models': [
        {'id': 'model-alpha', 'name': 'Alpha', 'efforts': <String>[]},
        {'id': '', 'name': 'Blank', 'efforts': <String>[]},
        {'id': '   ', 'name': 'Spaces', 'efforts': <String>[]},
      ],
    }))!;
    expect(choices.known, isTrue);
    expect(choices.isStale, isTrue);
    expect(choices.staleBecause, 'gateway returned HTTP 500');
    expect(choices.ageSeconds, 720);
    expect(choices.listedAt, 1700000000);
    expect(choices.models.map((m) => m.id), ['model-alpha']);
    final stamped = choices.at(DateTime.fromMillisecondsSinceEpoch(1700000720 * 1000, isUtc: true));
    expect(stamped.staleBecause, 'gateway returned HTTP 500');
    expect(stamped.ageSeconds, 720);
    expect(stamped.listedAt, 1700000000);
  });

  test('keptOnFailure keeps the models and records reason and age', () {
    final t0 = DateTime.fromMillisecondsSinceEpoch(1700000000 * 1000, isUtc: true);
    final good = SourceChoices(
      known: true,
      models: const [ModelChoice(id: 'm1', name: 'Model 1')],
    ).at(t0);
    final kept = good.keptOnFailure('HTTP 500', t0.add(const Duration(minutes: 15)));
    expect(kept.known, isTrue);
    expect(kept.isStale, isTrue);
    expect(kept.staleBecause, 'HTTP 500');
    expect(kept.ageSeconds, 900);
    expect(kept.models.map((m) => m.id), ['m1']);
  });
}
