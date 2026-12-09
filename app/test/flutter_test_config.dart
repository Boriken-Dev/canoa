import 'dart:async';

import 'package:flutter/foundation.dart';

import 'fixtures/providers_fixture.dart';
import 'fixtures/sample_render.dart';
import 'fixtures/vendor_looks_fixture.dart';

/// With CANOA_SAMPLES_DIR set, every golden a test draws is written there with real fonts rather than compared. Every test starts
/// with the families and the agents a host lists, as an app connected to one does; a test of the other case clears them first.
/// A test in a browser (`--platform chrome`) gets none of this: the fixtures are read from disk, which a page cannot do.
Future<void> testExecutable(FutureOr<void> Function() testMain) async {
  if (kIsWeb) {
    return testMain();
  }
  listCrateLooks();
  listBundledProviders();
  return renderSamplesIfAsked(testMain);
}
