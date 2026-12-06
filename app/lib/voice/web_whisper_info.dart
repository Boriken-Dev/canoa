import 'speech_backend.dart';

/// The id `[voice] backend` names Whisper in the page by.
const webWhisperId = 'web-whisper';

/// What Settings calls Whisper in the page.
const webWhisperName = 'Whisper in this browser';

/// What happens to the audio, which Settings says before anything is recorded.
const webWhisperWhere = SpeechWhere(
  place: SpeechPlace.thisDevice,
  leaves: AudioLeaves.no,
  words: 'Whisper runs in this page, on this device\'s processor, and the audio is never sent anywhere. The first time, the model is '
      'downloaded from its publisher (Hugging Face) and kept in the browser; the host\'s page policy has to allow that address.',
);
