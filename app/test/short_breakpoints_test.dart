// A window lower than 480 gets caney's narrow rail only where its width gave the labelled one: Canoa has none, so the desktop's frame
// and the extension's panel look at a low height as they do at a tall one.
import 'package:canoa/shell/shell.dart';
import 'package:caney/shell.dart' show ShellForm;
import 'package:flutter_test/flutter_test.dart';

void main() {
  const sizes = [(360.0, 400.0), (360.0, 800.0), (1000.0, 400.0), (1000.0, 800.0), (1600.0, 300.0), (1600.0, 900.0), (700.0, 300.0)];

  test('the desktop frame has the same form at every height', () {
    for (final (width, height) in sizes) {
      expect(canoaBreakpoints.formFor(width, height), canoaBreakpoints.formFor(width), reason: '${width}x$height');
    }
    expect(canoaBreakpoints.formFor(1000, 400), ShellForm.iconRail);
    expect(canoaBreakpoints.formFor(700, 300), ShellForm.drawer);
  });

  test('the extension\'s panel is the drawer at 360x400 as at 360x800, and at any size', () {
    for (final (width, height) in sizes) {
      expect(panelViewBreakpoints.formFor(width, height), ShellForm.drawer, reason: '${width}x$height');
    }
  });
}
