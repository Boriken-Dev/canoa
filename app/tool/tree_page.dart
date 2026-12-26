// The viewer of JSON, YAML and TOML as a bare Flutter page for a browser measurement: a document of 50,000 values is opened and one
// letter is typed in the filter, and the two times are written into the page (`data-result` of the body) for the run to read. Built with
//   flutter build web --release --no-web-resources-cdn -t tool/tree_page.dart -o <dir>
// and read with the browser's `--headless --dump-dom`.
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';
import 'dart:typed_data';

import 'package:canoa/files/viewers/file_sample.dart';
import 'package:canoa/files/viewers/structured_viewer.dart';
import 'package:canoa/served/host_files.dart';
import 'package:canoa/theme/look.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

EditableTextState? _field(Element root) {
  EditableTextState? found;
  void visit(Element element) {
    if (found != null) return;
    if (element is StatefulElement && element.state is EditableTextState) {
      found = element.state as EditableTextState;
      return;
    }
    element.visitChildren(visit);
  }

  visit(root);
  return found;
}

bool _shows(Element root, String text) {
  var seen = false;
  void visit(Element element) {
    if (seen) return;
    final widget = element.widget;
    if (widget is RichText && widget.text.toPlainText().contains(text)) {
      seen = true;
      return;
    }
    element.visitChildren(visit);
  }

  visit(root);
  return seen;
}

Future<void> _until(bool Function() done) async {
  final watch = Stopwatch()..start();
  while (!done() && watch.elapsedMilliseconds < 60000) {
    await WidgetsBinding.instance.endOfFrame;
  }
}

Future<void> main() async {
  try {
    await _measure();
  } on Object catch (error, stack) {
    // ignore: avoid_print
    print('TREE_RESULT failed: $error $stack');
  }
}

Future<void> _measure() async {
  WidgetsFlutterBinding.ensureInitialized();
  final big = jsonEncode({
    'items': [for (var at = 0; at < 10000; at++) {'name': 'n$at', 'size': at, 'flag': at.isEven, 'note': null}],
  });
  final bytes = Uint8List.fromList(utf8.encode(big));
  final sample = FileSample.of(HostFileRead(path: '/w/big.json', name: 'big.json', size: bytes.length, kind: 'text', truncated: false, bytes: bytes));
  final opened = Stopwatch();
  runWidget(_Views(opened, sample));
  await _until(() => WidgetsBinding.instance.platformDispatcher.views.isNotEmpty && opened.isRunning);
  await WidgetsBinding.instance.endOfFrame;
  final root = WidgetsBinding.instance.rootElement!;
  await _until(() => _shows(root, 'items'));
  await WidgetsBinding.instance.endOfFrame;
  final open = opened.elapsedMilliseconds;

  final typed = Stopwatch()..start();
  _field(root)!.updateEditingValue(const TextEditingValue(text: 'n9', selection: TextSelection.collapsed(offset: 2)));
  await _until(() => _shows(root, 'matches'));
  await WidgetsBinding.instance.endOfFrame;
  final letter = typed.elapsedMilliseconds;
  final result = 'values=50000 open_ms=$open one_letter_ms=$letter (of which ${StructuredTree.filterDelay.inMilliseconds} is the wait after the last key)';
  // ignore: avoid_print
  print('TREE_RESULT $result');
  final document = globalContext.getProperty<JSObject>('document'.toJS);
  document.getProperty<JSObject>('body'.toJS).callMethod('setAttribute'.toJS, 'data-result'.toJS, result.toJS);
}

/// The page's one view, which the host page adds once the engine runs: the tree is built when it is there, and that is when the time starts.
final class _Views extends StatefulWidget {
  const _Views(this.clock, this.sample);

  final Stopwatch clock;
  final FileSample sample;

  @override
  State<_Views> createState() => _ViewsState();
}

final class _ViewsState extends State<_Views> with WidgetsBindingObserver {
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  @override
  void didChangeMetrics() => setState(() {});

  @override
  Widget build(BuildContext context) {
    final views = WidgetsBinding.instance.platformDispatcher.views;
    if (views.isEmpty) return const ViewCollection(views: []);
    if (!widget.clock.isRunning) widget.clock.start();
    return ViewCollection(
      views: [
        View(
          view: views.first,
          child: MaterialApp(theme: themeFor(LookId.canoa, Brightness.dark), home: Scaffold(body: StructuredTree(sample: widget.sample, format: StructuredFormat.json))),
        ),
      ],
    );
  }
}
