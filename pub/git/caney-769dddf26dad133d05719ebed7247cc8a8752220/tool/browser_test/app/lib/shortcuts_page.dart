// The page `tool/browser_test/shortcuts.mjs` drives (the test app opened with `?shortcuts`): one `ShortcutTable`, three of its
// shortcuts bound by `bindings`, two by `bind` and one by `handler`, with a key of its `also`. What ran, what has a chord and
// whether this is a release build are read through `window.probeShortcuts()`; `window.setShortcuts(json)` gives the person's keys.
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:caney/caney.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

final shortcutsMode = Uri.base.queryParameters.containsKey('shortcuts');

final _specs = [
  const ShortcutSpec(id: 'edit', what: 'Edit', keys: 'Ctrl+E'),
  const ShortcutSpec(id: 'find', what: 'Find', keys: 'Ctrl+K'),
  const ShortcutSpec(id: 'bold', what: 'Bold', keys: 'Ctrl+B'),
  const ShortcutSpec(id: 'next', what: 'Next', keys: 'Alt+N'),
  const ShortcutSpec(id: 'previous', what: 'Previous', keys: 'Alt+P'),
  ShortcutSpec(
    id: 'play',
    what: 'Play',
    keys: 'Ctrl+J',
    also: {LogicalKeyboardKey.keyG},
  ),
];

final _table = ValueNotifier(ShortcutTable(_specs));
final _ran = <String>[];

// The table the bindings are made of: the person's keys count once a frame has drawn them.
ShortcutTable? _drawn;

Widget shortcutsPage() {
  globalContext['probeShortcuts'] = ((JSString chords) {
    final table = _table.value;
    return jsonEncode({
      'release': kReleaseMode,
      'drawn': identical(_drawn, table),
      'ran': _ran,
      'takenBy': {
        for (final chord in jsonDecode(chords.toDart) as List<Object?>)
          '$chord': table.takenBy('$chord')?.id,
      },
    }).toJS;
  }).toJS;
  globalContext['clearShortcuts'] = (() => _ran.clear()).toJS;
  globalContext['setShortcuts'] = ((JSString overrides) {
    _table.value = ShortcutTable(
      _specs,
      overrides: (jsonDecode(overrides.toDart) as Map<String, Object?>)
          .cast<String, String>(),
    );
  }).toJS;
  return const MaterialApp(
    debugShowCheckedModeBanner: false,
    home: Scaffold(body: _Bound()),
  );
}

class _Bound extends StatelessWidget {
  const _Bound();

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: _table,
    builder: (context, table, _) {
      _drawn = table;
      return CallbackShortcuts(
        bindings: table.bindings({
          for (final id in ['edit', 'find', 'bold']) id: () => _ran.add(id),
        }),
        child: CallbackShortcuts(
          bindings: table.bind({
            for (final id in ['next', 'previous']) id: () => _ran.add(id),
          }).bindings,
          child: Focus(
            autofocus: true,
            onKeyEvent: table.handler({
              'play': () {
                _ran.add('play');
                return true;
              },
            }),
            child: const Center(child: Text('shortcuts')),
          ),
        ),
      );
    },
  );
}
