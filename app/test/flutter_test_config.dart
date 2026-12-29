import 'dart:async';

import 'package:flutter/foundation.dart';

import 'fixtures/guatiao_fixture.dart' show giveGuatiaoLibrary;
import 'fixtures/own_environment.dart' show ownEnvironment;
import 'fixtures/test_files.dart' show useTestFiles;
import 'fixtures/providers_fixture.dart';
import 'fixtures/sample_render.dart';
import 'fixtures/vendor_looks_fixture.dart';

/// The process's environment is the test's own ([ownEnvironment]). With CANOA_SAMPLES_DIR set, every golden a test draws is written there with real fonts rather than compared. Every test starts
/// with the families and the agents a host lists, as an app connected to one does; a test of the other case clears them first.
/// Off the web, files dropped and pasted come through caney's stand-ins for the system's calls ([useTestFiles]), never the person's
/// clipboard. Guatiao's library, the host's own file, is given to the form's packages when one is built or named (a test that draws a
/// form skips with the reason when not: see `fixtures/guatiao_fixture.dart`). A test in a browser (`--platform chrome`) gets none of this: the fixtures are read from disk, which a page cannot do.
Future<void> testExecutable(FutureOr<void> Function() testMain) async {
  if (kIsWeb) {
    return testMain();
  }
  ownEnvironment();
  useTestFiles();
  giveGuatiaoLibrary();
  listCrateLooks();
  listBundledProviders();
  return renderSamplesIfAsked(testMain);
}
