import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:new_app/settings.dart';

import 'memory_store.dart';

void main() {
  test('a change keeps what another tab chose before it', () async {
    final kept = <String, String>{};
    Settings open() => Settings(MemoryStore(kept, 'settings'));
    final here = open(), there = open();
    var told = 0;
    there.addListener(() => told++);
    await here.change(() => here.theme = ThemeMode.dark);
    there.take();
    there.take();
    expect((there.theme, told), (ThemeMode.dark, 1));
    await there.change(() => there.names = true);
    final next = open();
    expect((next.theme, next.names), (ThemeMode.dark, true));
  });
}
