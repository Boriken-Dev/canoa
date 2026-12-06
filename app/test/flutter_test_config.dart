import 'dart:async';

import 'package:canoa/surfaces/terminal_surface.dart';

import 'fixtures/providers_fixture.dart';
import 'fixtures/sample_render.dart';
import 'fixtures/vendor_looks_fixture.dart';

/// With CANOA_SAMPLES_DIR set, every golden a test draws is written there with real fonts rather than compared. Every test starts
/// with the families and the agents a host lists, as an app connected to one does; a test of the other case clears them first.
Future<void> testExecutable(FutureOr<void> Function() testMain) async {
  listCrateLooks();
  listBundledProviders();
  // The terminal's library is in before a test starts, as it is once the page has been used or has prefetched it.
  await TerminalSurface.load();
  return renderSamplesIfAsked(testMain);
}
