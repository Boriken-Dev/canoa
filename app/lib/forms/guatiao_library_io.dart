import 'dart:ffi';
import 'dart:io';

import 'package:canoa_native/canoa_native.dart' show CanoaNative;
import 'package:guatiao/ffi.dart' as guatiao;

import 'guatiao_unavailable.dart';

bool _given = false;

/// Gives guatiao's packages the open library [library], the one that carries their C functions, before anything is drawn.
///
/// The app does it itself at its start ([load]); a test that has a built library of its own does it with that one.
void useGuatiaoLibrary(DynamicLibrary library, {String path = '<given>'}) {
  guatiao.useLibrary(library, path: path);
  _given = true;
}

/// Opens the library the running application carries (`canoa_ffi`, beside the executable, in its `lib` folder or in its framework),
/// which exports guatiao's functions as well as the host's, and gives it to guatiao's packages. A library given before
/// ([useGuatiaoLibrary]) is the one used.
Future<void> load() async {
  if (_given) return;
  final where = CanoaNative.beside(Platform.resolvedExecutable);
  try {
    useGuatiaoLibrary(DynamicLibrary.open(where), path: where);
  } on Object catch (error) {
    throw GuatiaoUnavailable('form.unavailable.native', '$where: $error');
  }
}
