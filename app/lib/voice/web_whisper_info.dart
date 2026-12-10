import '../l10n/app_text.dart';
import 'speech_backend.dart';

/// The id `[voice] backend` names Whisper in the page by.
const webWhisperId = 'web-whisper';

/// What Settings calls Whisper in the page, in the language shown now.
String get webWhisperName => AppText.current('speech.whisper_name');

/// What happens to the audio, which Settings says before anything is recorded.
SpeechWhere get webWhisperWhere =>
    SpeechWhere(place: SpeechPlace.thisDevice, leaves: AudioLeaves.no, words: AppText.current('speech.whisper_where'));
