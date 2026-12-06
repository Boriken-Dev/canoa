import 'record_capture.dart';
import 'speech_backend.dart';
import 'web_whisper.dart';
import 'web_whisper_runtime.dart';

/// Whisper in the page, with the browser's microphone: the library the web build loads the first time a dictation needs it.
SpeechBackend createWebWhisper() => WebWhisper(platformWhisperRuntime()!, const RecordCapture());
