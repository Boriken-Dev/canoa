import 'package:guatiao/guatiao.dart' as guatiao;
import 'package:web/web.dart' as web;

import 'guatiao_unavailable.dart';

/// Where the page's build puts the module (`app/tool/build_guatiao.py`), when the page does not say otherwise.
const String _plain = 'guatiao/guatiao_intake.wasm';

/// The module a page's `index.html` names in `<meta name="guatiao-module">`: a build that names files for their contents says the
/// name it gave this one there.
String _address() {
  final named = web.document.querySelector('meta[name="guatiao-module"]')?.getAttribute('content');
  return named == null || named.isEmpty ? _plain : named;
}

/// Fetches the module that carries guatiao's functions and makes it the one every surface uses.
Future<void> load() async {
  final address = _address();
  try {
    await guatiao.loadModule(Uri.parse(address));
  } on Object catch (error) {
    throw GuatiaoUnavailable('form.unavailable.web', '$address: $error');
  }
}
