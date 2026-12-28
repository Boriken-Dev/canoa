// The page `tool/browser_test/secret.mjs` drives (the test app opened with `?secret`): secrets to reveal and copy, a copy of the app's own, a
// field with a password and a window with the same. The script finds them as a screen reader does. With `?secret&field` there is the field
// alone and no semantics: F9 reveals what is in it, F8 opens a window with the same.
import 'dart:async';

import 'package:caney/caney.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

final secretMode = Uri.base.queryParameters.containsKey('secret');

Widget secretPage() {
  if (Uri.base.queryParameters.containsKey('field')) {
    return const _FieldApp(where: 'page');
  }
  SemanticsBinding.instance.ensureSemantics();
  return const _App(where: 'page');
}

class _App extends StatelessWidget {
  const _App({required this.where});

  final String where;

  @override
  Widget build(BuildContext context) => MaterialApp(
    debugShowCheckedModeBanner: false,
    theme: ThemeData(colorSchemeSeed: Colors.teal),
    home: Material(
      child: Builder(
        builder: (context) => Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            for (final (name, value, clearAfter) in [
              ('Password', 'hunter2-$where', const Duration(seconds: 3)),
              ('Kept', 'hunter2-kept', null),
              ('Locked', null, null),
            ])
              SecretText(
                id: name,
                name: name,
                hideAfter: const Duration(seconds: 4),
                clearAfter: clearAfter,
                // Longer than the click's own turn.
                fetch: () => Future.delayed(
                  const Duration(milliseconds: 300),
                  () => value,
                ),
              ),
            _Field(where: where),
            TextButton(
              onPressed: () => unawaited(
                writeClipboard(
                  context,
                  const ClipboardOffer(text: ClipValue('the app\'s own')),
                ),
              ),
              child: const Text('Copy other'),
            ),
            TextButton(
              onPressed: () => AppWindows.of(context).open(
                WindowRequest(
                  kind: 'secret',
                  title: 'secret',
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

class _Field extends StatefulWidget {
  const _Field({required this.where, this.autofocus = false});

  final String where;
  final bool autofocus;

  @override
  State<_Field> createState() => _FieldState();
}

class _FieldState extends State<_Field> {
  late final _text = TextEditingController(text: 'zebra-${widget.where}');
  bool _seen = false;

  void _turn() => setState(() => _seen = !_seen);

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) =>
      SizedBox(width: 300, child: _holding(context));

  // Under the field, what Flutter holds of it: the engine's element may differ.
  Widget _holding(BuildContext context) => Column(
    mainAxisSize: MainAxisSize.min,
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      _keys(context),
      ValueListenableBuilder(
        valueListenable: _text,
        builder: (context, value, _) => Text('Holds [${value.text}]'),
      ),
    ],
  );

  Widget _keys(BuildContext context) => CallbackShortcuts(
    bindings: {
      const SingleActivator(LogicalKeyboardKey.f9): _turn,
      const SingleActivator(LogicalKeyboardKey.f8): () =>
          AppWindows.of(context).open(
            WindowRequest(
              kind: 'field',
              title: 'field',
              size: const Size(500, 400),
              builder: (_) => const _FieldApp(where: 'window'),
            ),
          ),
    },
    child: SecretField(
      clearAfter: const Duration(seconds: 3),
      builder: (context, menu) => TextField(
        controller: _text,
        autofocus: widget.autofocus,
        obscureText: !_seen,
        contextMenuBuilder: menu,
        decoration: InputDecoration(
          labelText: 'Typed',
          suffixIcon: IconButton(
            tooltip: 'Turn the field',
            icon: const Icon(Icons.visibility_outlined),
            onPressed: _turn,
          ),
        ),
      ),
    ),
  );
}

class _FieldApp extends StatelessWidget {
  const _FieldApp({required this.where});

  final String where;

  @override
  Widget build(BuildContext context) => MaterialApp(
    debugShowCheckedModeBanner: false,
    home: Material(
      child: Center(child: _Field(where: where, autofocus: true)),
    ),
  );
}
