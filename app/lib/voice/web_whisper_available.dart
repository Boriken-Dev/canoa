import 'web_whisper_available_stub.dart' if (dart.library.js_interop) 'web_whisper_available_web.dart' as platform;

/// Whether this page can run Whisper: it has a web worker and WebAssembly. No other platform runs it.
bool get webWhisperAvailable => platform.available;
