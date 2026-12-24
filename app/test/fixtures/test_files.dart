// Files dropped and pasted off the web, through caney's own seam for tests: its drop targets and paste keys run as in the app,
// with nothing registered with the system and the person's clipboard never read.
import 'package:caney/testing.dart' show TestDesktopFiles;
import 'package:flutter_test/flutter_test.dart';

TestDesktopFiles? _current;

/// The drops and pastes of the test that runs.
TestDesktopFiles get testFiles => _current!;

/// Puts caney's stand-ins in place for each test of the file, and takes them away after it.
void useTestFiles() {
  setUp(() => _current = TestDesktopFiles());
  tearDown(() {
    _current?.dispose();
    _current = null;
  });
}

/// Has the clipboard of the test that runs answer late, as Linux's does: call before the app is pumped, and `testFiles.answer()`
/// to let it answer.
void lateTestFiles() {
  _current?.dispose();
  _current = TestDesktopFiles(answersLate: true);
}

/// Drops [paths] at [where], a point of the view [viewId] (the test's own by default). Answers whether an area took them.
Future<bool> dropFiles(WidgetTester tester, List<String> paths, Offset where, {int? viewId}) async {
  final took = testFiles.drop(paths, where, viewId: viewId);
  await tester.pump();
  return took;
}
