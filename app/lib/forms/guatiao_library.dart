/// Whether guatiao's functions are there for a form to call, and getting them there.
///
/// A form (`shared_form.dart`) is drawn by guatiao's own widgets, which call its C functions: on a desktop they are in the host's
/// library (`canoa_ffi`, which the app carries and loads at its start), on the web in one WebAssembly module the page fetches. The
/// desktop's is opened by [startGuatiao] at the app's start; the page's is only started there, and a form waits for it ([loadGuatiao])
/// before it is drawn, so the first frame never does.
library;

import 'dart:async';

import 'package:flutter/foundation.dart';

import 'guatiao_library_web.dart' if (dart.library.io) 'guatiao_library_io.dart' as platform;
import 'guatiao_unavailable.dart';

export 'guatiao_unavailable.dart';

Future<void>? _loading;
bool _ready = false;

/// A loader of a test's own, in place of the platform's.
@visibleForTesting
Future<void> Function()? loaderForTest;

/// Whether guatiao's functions have been found: a form can then be made at once.
bool get guatiaoIsReady => _ready;

/// Finds guatiao's functions, once; completes when they are there, or fails with a [GuatiaoUnavailable] that says why. The next form
/// looks again after a failure: a page's connection may be back.
Future<void> loadGuatiao() => _loading ??= (loaderForTest ?? platform.load)().then((_) => _ready = true).onError<Object>((error, stack) {
  _loading = null;
  return Future<bool>.error(error, stack);
});

/// Starts [loadGuatiao] at the app's start without waiting for it, so that a form drawn later finds it done.
void startGuatiao() => loadGuatiao().ignore();

/// Forgets that the functions were looked for, for a test that makes them fail and then work.
@visibleForTesting
void forgetGuatiaoLoading() {
  _loading = null;
  _ready = false;
}
