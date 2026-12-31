// The page `tool/browser_test/person_here.mjs` drives (the test app opened with `?person`): `WhenAway` around the app with 5 seconds, a field
// and a button that opens a window with the same. What was told is read back through `window.probePerson()`.
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:caney/caney.dart';
import 'package:flutter/semantics.dart';
import 'package:material_ui/material_ui.dart';

final personMode = Uri.base.queryParameters.containsKey('person');

final _said = <String>[];
final _events = <String>[];

Widget personPage() {
  SemanticsBinding.instance.ensureSemantics();
  personHere.events.listen((event) => _events.add(event.name));
  globalContext['probePerson'] = (() => _probe().toJS).toJS;
  return WhenAway(
    after: const Duration(seconds: 5),
    onAway: (reason) => _said.add(reason.name),
    onBack: () => _said.add('back'),
    child: const _App(where: 'page'),
  );
}

Future<JSString> _probe() async {
  final reach = await personHere.reach();
  final untouched = await personHere.untouchedFor();
  return jsonEncode({
    'said': _said,
    'events': _events,
    'reach': [reach.idle.name, reach.lock, reach.sleep],
    'untouched': untouched?.inMilliseconds,
  }).toJS;
}

class _App extends StatelessWidget {
  const _App({required this.where});

  final String where;

  @override
  Widget build(BuildContext context) => MaterialApp(
    debugShowCheckedModeBanner: false,
    home: Material(
      child: Builder(
        builder: (context) => Column(
          children: [
            Text('The $where'),
            const TextField(decoration: InputDecoration(labelText: 'Words')),
            TextButton(
              onPressed: () => AppWindows.of(context).open(
                WindowRequest(
                  kind: 'person',
                  title: 'person',
                  size: const Size(500, 400),
                  builder: (_) => const _App(where: 'window'),
                ),
              ),
              child: const Text('Open window'),
            ),
          ],
        ),
      ),
    ),
  );
}
