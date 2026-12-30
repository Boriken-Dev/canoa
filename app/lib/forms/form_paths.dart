import 'package:caney/window_files.dart';
import 'package:guatiao_flutter/guatiao_flutter.dart' show PathKind;
import 'package:material_ui/material_ui.dart';

/// Asks the person for the path of [kind] over the window of [context]; null when nothing was chosen.
typedef ChooseFormPath = Future<String?> Function(BuildContext context, PathKind kind);

/// Gives the forms under it the button that chooses a path (a member of `format` `file-path`, `new-file-path` or `folder-path`).
///
/// It stands only where the host that reads the path is on the computer the dialog shows. Elsewhere (a web page, which is given no path
/// by its browser and whose host is another computer) there is none, and the path is typed.
class FormPaths extends InheritedWidget {
  const FormPaths({super.key, required this.choose, required super.child});

  /// Null for no button.
  final ChooseFormPath? choose;

  static ChooseFormPath? of(BuildContext context) => context.dependOnInheritedWidgetOfExactType<FormPaths>()?.choose;

  @override
  bool updateShouldNotify(FormPaths old) => choose != old.choose;
}

/// [ChooseFormPath] with the operating system's dialogs. A new file is only named: nothing is made or replaced.
Future<String?> chooseSystemPath(BuildContext context, PathKind kind) async {
  switch (kind) {
    case PathKind.file:
      final answer = await pickFiles(context, multiple: false);
      return answer is PickedFiles ? answer.files.first.path : null;
    case PathKind.newFile:
      final answer = await pickNewFile(context);
      return answer is PickedNewFile ? answer.path : null;
    case PathKind.folder:
      final answer = await pickFolder(context);
      return answer is PickedFolder ? answer.path : null;
  }
}
