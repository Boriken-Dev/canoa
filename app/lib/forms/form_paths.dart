import 'package:material_ui/material_ui.dart';

/// Says whether the host that reads the paths of the forms under it is on the computer the dialog shows. Only there does a path
/// member (`file-path`, `new-file-path`, `folder-path`) have a system chooser; elsewhere (a web page, another computer's host) the
/// path is typed. With none over a form, its paths are typed.
class FormPaths extends InheritedWidget {
  const FormPaths({super.key, required this.local, required super.child});

  final bool local;

  static bool of(BuildContext context) => context.dependOnInheritedWidgetOfExactType<FormPaths>()?.local ?? false;

  @override
  bool updateShouldNotify(FormPaths old) => local != old.local;
}
