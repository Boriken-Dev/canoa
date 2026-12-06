import 'package:canoa/shell/idle_prefetch.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('the libraries load one after another, each after the page was idle, and none before the first idle moment', () async {
    final events = <String>[];
    await prefetchWhenIdle(
      [
        () async => events.add('load settings'),
        () async => events.add('load store'),
      ],
      idle: () async => events.add('idle'),
      savingData: () => false,
    );
    expect(events, ['idle', 'load settings', 'idle', 'load store', 'idle']);
  });

  test('nothing is loaded on a connection that asks to save data, and the page is not waited for', () async {
    final events = <String>[];
    await prefetchWhenIdle(
      [() async => events.add('load')],
      idle: () async => events.add('idle'),
      savingData: () => true,
    );
    expect(events, isEmpty);
  });

  test('a library that fails to load does not stop the others', () async {
    final events = <String>[];
    await prefetchWhenIdle(
      [
        () async => throw StateError('offline'),
        () async => events.add('load store'),
      ],
      idle: () async {},
      savingData: () => false,
    );
    expect(events, ['load store']);
  });

  test('where the code is not split the prefetch finishes at once', () async {
    var loaded = 0;
    await prefetchWhenIdle([() async => loaded++, () async => loaded++]);
    expect(loaded, 2);
  });
}
