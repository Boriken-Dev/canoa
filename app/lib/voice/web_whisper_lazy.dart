import 'dart:async';

import 'speech_backend.dart';
import 'web_whisper_available.dart' as available;
import 'web_whisper_backend.dart' deferred as whisper;
import 'web_whisper_info.dart';

/// Whisper in the page as a speech service whose code, and the microphone's, is fetched when a dictation first needs it: what is known
/// without it (the name, where the audio goes) is answered at once, and the rest waits for the library. Null where the page cannot
/// run a worker and WebAssembly.
SpeechBackend? lazyWebWhisper() => available.webWhisperAvailable ? LazyWebWhisper(_load) : null;

Future<SpeechBackend> _load() async {
  await whisper.loadLibrary();
  return whisper.createWebWhisper();
}

/// Loads the library [lazyWebWhisper] waits for, as the web build's idle prefetch does; a page that cannot run Whisper loads nothing.
Future<void> prefetchWebWhisper() => available.webWhisperAvailable ? whisper.loadLibrary() : Future.value();

final class LazyWebWhisper implements SpeechBackend {
  LazyWebWhisper(this._load);

  final Future<SpeechBackend> Function() _load;
  final _levels = StreamController<double>.broadcast();
  Future<SpeechBackend>? _backend;
  SpeechBackend? _loaded;
  bool _cancelled = false;

  Future<SpeechBackend> get _ready => _backend ??= _load().then((backend) {
    _loaded = backend;
    _levels.addStream(backend.levels);
    return backend;
  }, onError: (Object error) {
    _backend = null;
    throw error;
  });

  @override
  String get id => webWhisperId;

  @override
  String get name => webWhisperName;

  @override
  SpeechWhere get where => webWhisperWhere;

  @override
  Future<List<SpeechChoice>> models() async => (await _ready).models();

  @override
  Future<List<SpeechChoice>> languages() async => const [];

  @override
  Future<List<SpeechChoice>> devices() async => const [];

  @override
  Stream<double> get levels => _levels.stream;

  @override
  Stream<Transcript> start({String? device, String? language, String? model, VoiceProfile? profile}) {
    _cancelled = false;
    return _run(device, language, model, profile);
  }

  Stream<Transcript> _run(String? device, String? language, String? model, VoiceProfile? profile) async* {
    final backend = await _ready;
    // A cancel that came while the library was loading ends the dictation before the microphone opens.
    if (_cancelled) return;
    yield* backend.start(device: device, language: language, model: model, profile: profile);
  }

  @override
  Future<void> stop() async => _loaded?.stop();

  @override
  Future<void> cancel() async {
    _cancelled = true;
    await _loaded?.cancel();
  }
}
