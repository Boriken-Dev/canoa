import 'dart:ffi';
import 'dart:io';

import 'package:canoa/forms/guatiao_library_io.dart' show useGuatiaoLibrary;
import 'package:flutter_test/flutter_test.dart';

/// Why a test that draws a form cannot run here, or null when guatiao's library was given: `skip: guatiaoSkip` skips it with this reason,
/// so a run without the library says so and never counts the test as passed.
String? get guatiaoSkip => _skip;
String? _skip;
bool _tried = false;

/// The name of the host's library on this system, as cargo writes it.
String get _libraryName => Platform.isWindows
    ? 'canoa_ffi.dll'
    : Platform.isMacOS
        ? 'libcanoa_ffi.dylib'
        : 'libcanoa_ffi.so';

/// The file `CANOA_TEST_LIBRARY` names, else the one `cargo build -p canoa-ffi --lib` wrote under the workspace's target folder (or
/// `CARGO_TARGET_DIR`), the debug build before the release one.
String? _find() {
  final named = Platform.environment['CANOA_TEST_LIBRARY'];
  if (named != null && named.isNotEmpty) return named;
  final target = Platform.environment['CARGO_TARGET_DIR'];
  final folders = [
    if (target != null && target.isNotEmpty) target,
    '${Directory.current.path}${Platform.pathSeparator}..${Platform.pathSeparator}target',
  ];
  for (final folder in folders) {
    for (final profile in const ['debug', 'release']) {
      final file = File('$folder${Platform.pathSeparator}$profile${Platform.pathSeparator}$_libraryName');
      if (file.existsSync()) return file.path;
    }
  }
  return null;
}

/// Gives guatiao's packages the host's library, once, before a test draws a form. [guatiaoSkip] says why when it cannot.
void giveGuatiaoLibrary() {
  if (_tried) return;
  _tried = true;
  final path = _find();
  if (path == null) {
    _skip = 'needs the host library, which carries guatiao: build it (cargo build -p canoa-ffi --lib) or name it with CANOA_TEST_LIBRARY';
    return;
  }
  try {
    useGuatiaoLibrary(DynamicLibrary.open(path), path: path);
  } on Object catch (error) {
    _skip = 'the host library $path does not load: $error';
  }
}

/// A widget test that draws a form: it runs with guatiao's library, and without one it is reported as skipped with the reason, never
/// as passed.
void testForm(String description, Future<void> Function(WidgetTester tester) body, {Timeout? timeout}) {
  testWidgets(description, (tester) async {
    final why = guatiaoSkip;
    if (why != null) {
      markTestSkipped(why);
      return;
    }
    await body(tester);
  }, timeout: timeout);
}
