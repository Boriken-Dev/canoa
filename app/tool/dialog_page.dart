// A form dialog as a bare Flutter page for a browser test: one button opens `showFormDialog` over a text field and a Save button, so
// the dialog's size at a phone's width, Escape with something written and the question it asks run through the engine's real
// keyboard handling. Built beside the app with
//   flutter build web --release --no-web-resources-cdn -t tool/dialog_page.dart -o <dir>
// and driven by `clients/browser/chromium/e2e/dialog_phone.mjs`, which asks the page what is open through `dialogState()`.
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:caney/shell.dart' show ShellDialog;
import 'package:canoa/forms/form_dialog.dart';
import 'package:canoa/popout/platform.dart' as platform;
import 'package:material_ui/material_ui.dart';

const _field = Key('page-field');
const _save = Key('page-save');

bool _has(Key key) {
  var found = false;
  void visit(Element element) {
    if (found) return;
    if (element.widget.key == key) {
      found = true;
      return;
    }
    element.visitChildren(visit);
  }

  WidgetsBinding.instance.rootElement?.visitChildren(visit);
  return found;
}

Rect? _rect(Key key) {
  Rect? box;
  void visit(Element element) {
    if (box != null) return;
    if (element.widget.key == key && element.renderObject is RenderBox) {
      final render = element.renderObject! as RenderBox;
      box = render.localToGlobal(Offset.zero) & render.size;
      return;
    }
    element.visitChildren(visit);
  }

  WidgetsBinding.instance.rootElement?.visitChildren(visit);
  return box;
}

final class _Form extends StatelessWidget {
  const _Form({required this.guard});

  final DialogGuard guard;

  @override
  Widget build(BuildContext context) {
    final text = TextEditingController();
    guard.dirty = () => text.text.isNotEmpty;
    return ShellDialog(
      title: 'Add a name',
      body: TextField(key: _field, controller: text, autofocus: true, decoration: const InputDecoration(labelText: 'Name')),
      actions: [
        TextButton(onPressed: () => Navigator.pop(context), child: const Text('Cancel')),
        FilledButton(key: _save, onPressed: () => Navigator.pop(context, text.text), child: const Text('Save')),
      ],
    );
  }
}

void main() {
  var opened = 0;
  var closed = 0;
  String? kept;
  globalContext['dialogState'] = (() {
    final rect = _rect(_save);
    final field = _rect(_field);
    String box(Rect? r) => r == null ? 'null' : '[${r.left.round()},${r.top.round()},${r.width.round()},${r.height.round()}]';
    return '{"opened":$opened,"closed":$closed,"kept":${kept == null ? 'null' : '"$kept"'},"form":${_has(_field)},"asks":${_has(const Key('dialog-discard'))},"discard":${box(_rect(const Key('dialog-discard')))},"save":${box(rect)},"field":${box(field)}}'.toJS;
  }).toJS;
  platform.startApp(MaterialApp(
    debugShowCheckedModeBanner: false,
    theme: ThemeData.dark(),
    home: Builder(
      builder: (context) => Scaffold(
        body: Align(
          alignment: Alignment.topLeft,
          child: FilledButton(
            onPressed: () async {
              opened++;
              kept = await showFormDialog<String>(context, builder: (_, guard) => _Form(guard: guard));
              closed++;
            },
            child: const Text('Open the form'),
          ),
        ),
      ),
    ),
  ));
}
