// Where a remote begins: a page whose rows come late, one put in its place, an empty page, and a dialog whose first
// control is a field. What has the focus is logged at each change, with whether a keyboard is on the screen.
import 'dart:async';

import 'package:caney/caney.dart';
import 'package:material_ui/material_ui.dart';

String? _said;

/// Logs the words of what has the focus.
void logFocus() => FocusManager.instance.addListener(() {
  final context = FocusManager.instance.primaryFocus?.context;
  String? words;
  void find(Element element) {
    if (words != null) return;
    if (element.widget case Text(:final data?)) words = data;
    element.visitChildren(find);
  }

  (context as Element?)?.visitChildren(find);
  final keyboard = context != null && View.of(context).viewInsets.bottom > 0;
  final said = '${words ?? context?.widget.runtimeType}, keyboard $keyboard';
  if (said != _said) debugPrint('lab focus: ${_said = said}');
});

void firstPage(BuildContext context, String value) => unawaited(
  Navigator.of(context, rootNavigator: true).push(
    MaterialPageRoute<void>(
      builder: (_) => _FirstPage(empty: value == 'empty'),
    ),
  ),
);

class _FirstPage extends StatefulWidget {
  const _FirstPage({required this.empty});

  final bool empty;

  @override
  State<_FirstPage> createState() => _FirstPageState();
}

class _FirstPageState extends State<_FirstPage> {
  // Which rows are there; 0 while they load.
  var _rows = 0;
  Timer? _later;

  @override
  void initState() {
    super.initState();
    _load(1);
  }

  void _load(int rows) {
    _later?.cancel();
    setState(() => _rows = 0);
    _later = Timer(
      const Duration(seconds: 1),
      () => setState(() => _rows = rows),
    );
  }

  @override
  void dispose() {
    _later?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    body: SafeArea(
      child: widget.empty
          ? EmptyState(
              title: 'Nothing here',
              actions: [
                FilledButton(onPressed: () {}, child: const Text('Look again')),
              ],
            )
          : FirstFocus(
              child: _rows == 0
                  ? const Center(child: CircularProgressIndicator())
                  : ListView(
                      children: [
                        const TextField(
                          decoration: InputDecoration(labelText: 'Find'),
                        ),
                        for (var i = 1; i < 5; i++)
                          ListTile(
                            title: Text('Row $_rows.$i'),
                            // The rows it stood in are replaced.
                            onTap: () => _load(_rows + 1),
                          ),
                      ],
                    ),
            ),
    ),
  );
}
