import 'dart:js_interop_unsafe';

import 'package:web/web.dart' as web;

/// The test `web_whisper_runtime_web.dart` makes before it starts a worker.
final available = web.window.has('Worker') && web.window.has('WebAssembly');
