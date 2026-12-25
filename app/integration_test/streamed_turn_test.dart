// What a streamed update costs in time, in the built app: the long conversation of `test/streamed_turn_test.dart` (the same scene),
// the updates of one message, and the build and raster time of each frame the engine reports, median and 95th percentile.
//
//   flutter test integration_test/streamed_turn_test.dart -d windows --profile
//
// Run it three times, on a machine with 14 GB of memory free and nothing else building, and write down what else ran. The counts
// (`test/streamed_turn_test.dart`) are the evidence; these times are a check on them. The app is the scene's own: an in-memory agent,
// no canoa.cfg, no registry key of the person's.

import 'package:flutter/scheduler.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';

import '../test/fixtures/streamed_turn.dart';

int _percentile(List<int> sorted, double p) => sorted.isEmpty ? 0 : sorted[((sorted.length - 1) * p).round()];

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('the updates of a message in a conversation of 500 entries: time of each frame', (tester) async {
    final turn = await pumpStreamedTurn(tester);
    final timings = <FrameTiming>[];
    void heard(List<FrameTiming> list) => timings.addAll(list);
    SchedulerBinding.instance.addTimingsCallback(heard);
    addTearDown(() => SchedulerBinding.instance.removeTimingsCallback(heard));
    for (var i = 2; i < streamedUpdates + 2; i++) {
      await turn.stream(i);
    }
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 500)));
    expect(timings, isNotEmpty, reason: 'the engine reported frames');
    final build = [for (final t in timings) t.buildDuration.inMicroseconds]..sort();
    final raster = [for (final t in timings) t.rasterDuration.inMicroseconds]..sort();
    // ignore: avoid_print
    print(
      'TIMES frames ${timings.length}: build median ${_percentile(build, 0.5)} us, p95 ${_percentile(build, 0.95)} us; '
      'raster median ${_percentile(raster, 0.5)} us, p95 ${_percentile(raster, 0.95)} us',
    );
  });
}
