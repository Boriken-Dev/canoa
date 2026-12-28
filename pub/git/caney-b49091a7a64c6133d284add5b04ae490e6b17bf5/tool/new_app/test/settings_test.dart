import 'package:caney/appearance.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:new_app/settings.dart';

import 'memory_store.dart';

void main() {
  test('a change keeps what another tab chose before it', () async {
    final kept = <String, String>{};
    Settings open() => Settings(MemoryStore(kept, 'settings'));
    final here = open(), there = open();
    var told = 0;
    there.addListener(() => told++);
    const chosen = AppearanceChoice(look: 'paper', mode: 'dark');
    await here.change(() => here.appearance = chosen);
    there.take();
    there.take();
    expect((there.appearance, told), (chosen, 1));
    await there.change(() => there.names = true);
    final next = open();
    expect((next.appearance, next.names), (chosen, true));
  });
}
