import 'dart:async';

import '../l10n/app_text.dart';

/// Where a speech service runs.
enum SpeechPlace {
  /// On this device, with no network involved.
  thisDevice('speech.place_device'),

  /// On a host the person added.
  host('speech.place_host'),

  /// A named service on the network, under an account or endpoint of its own.
  cloud('speech.place_cloud'),

  /// The operating system's service, which decides for itself whether it asks a server.
  system('speech.place_system');

  const SpeechPlace(this._key);
  final String _key;

  /// What it is called in the language shown now.
  String get label => AppText.current(_key);
}

/// Whether the audio leaves this device while it is being turned into text.
enum AudioLeaves { no, maybe, yes }

/// Where a backend turns speech into text, in words the page can show before anything is recorded.
final class SpeechWhere {
  const SpeechWhere({required this.place, required this.leaves, required this.words, this.endpoint});

  final SpeechPlace place;
  final AudioLeaves leaves;

  /// One or two sentences saying what happens to the audio.
  final String words;

  /// The account or address the audio goes to, when the backend has one of its own; null otherwise.
  final String? endpoint;
}

/// One thing a backend offers to choose from: a model, a language or an input device.
final class SpeechChoice {
  const SpeechChoice(this.id, this.label, [this.capabilities = const []]);
  final String id, label;

  /// What the host says the model can do (`speech_to_text`, `text_to_speech`); empty when it says nothing, which is not the same as
  /// none.
  final List<String> capabilities;

  /// Whether the host says what the model can do.
  bool get reportsCapabilities => capabilities.isNotEmpty;

  /// Whether the model reports [capability].
  bool can(String capability) => capabilities.contains(capability);
}

/// The [models] a use that needs [capability] can pick from: the ones that report it, then the ones that report nothing (kept apart
/// by the caller's list, and any typed name is still taken). A model that reports what it does and not this is left out.
({List<SpeechChoice> offered, List<SpeechChoice> unreported}) speechModelsFor(Iterable<SpeechChoice> models, String capability) => (
  offered: [for (final model in models) if (model.can(capability)) model],
  unreported: [for (final model in models) if (!model.reportsCapabilities) model],
);

/// What the person says of their own voice, so a provider can understand them better. It is only what they wrote in Settings,
/// never something worked out from their audio.
final class VoiceProfile {
  const VoiceProfile({this.accent, this.voice, this.vocabulary = const []});

  /// How they speak the language, in their words (`Puerto Rican Spanish`).
  final String? accent;

  /// Their voice, in their words (`female`, `male`, `child`).
  final String? voice;

  /// Names and words they say that a recognizer may get wrong.
  final List<String> vocabulary;

  bool get isEmpty => accent == null && voice == null && vocabulary.isEmpty;

  VoiceProfile copyWith({String? accent, bool clearAccent = false, String? voice, bool clearVoice = false, List<String>? vocabulary}) =>
      VoiceProfile(
        accent: clearAccent ? null : accent ?? this.accent,
        voice: clearVoice ? null : voice ?? this.voice,
        vocabulary: vocabulary ?? this.vocabulary,
      );

  @override
  bool operator ==(Object other) =>
      other is VoiceProfile &&
      other.accent == accent &&
      other.voice == voice &&
      other.vocabulary.length == vocabulary.length &&
      [for (var i = 0; i < vocabulary.length; i++) other.vocabulary[i] == vocabulary[i]].every((same) => same);

  @override
  int get hashCode => Object.hash(accent, voice, Object.hashAll(vocabulary));
}

/// What a backend has heard so far. A provisional transcript is replaced by the next one; a final one ends a phrase.
final class Transcript {
  const Transcript(this.text, {required this.isFinal, this.frontMatter = const {}});
  final String text;
  final bool isFinal;

  /// What the service knows about the speech besides the words (language detected, confidence, anything it wants the next model
  /// to know); empty when it says nothing.
  final Map<String, Object?> frontMatter;
}

/// Why a capture ended without a result the person asked for. [message] says it in words and never holds the audio or a key.
final class SpeechFailure implements Exception {
  const SpeechFailure(this.message);
  final String message;

  @override
  String toString() => message;
}

/// A way of turning the person's speech into text. Nothing here listens until [start] is called, and a failed backend
/// reports its failure: the app never hands the same audio to another one.
abstract interface class SpeechBackend {
  /// The id `[voice] backend` names.
  String get id;

  /// What Settings calls it.
  String get name;

  SpeechWhere get where;

  /// The models the backend has when it has several, else empty. Does not open the microphone.
  Future<List<SpeechChoice>> models();

  /// The languages it can tell apart, as far as it knows before a first capture; empty when it cannot say.
  Future<List<SpeechChoice>> languages();

  /// The input devices it can use besides the system's default; empty when it records from the default only.
  Future<List<SpeechChoice>> devices();

  /// Opens the microphone and turns what it hears into text until [stop] or [cancel], or the service ends the capture. The
  /// stream closes when the capture is over and carries a [SpeechFailure] when it failed. [profile] is what the person said of
  /// their own voice; a backend with no use for it ignores it.
  Stream<Transcript> start({String? device, String? language, String? model, VoiceProfile? profile});

  /// How loud the input is, from 0 to 1, while a capture runs.
  Stream<double> get levels;

  /// Ends the capture and lets the service finish the phrase it was hearing.
  Future<void> stop();

  /// Ends the capture and drops what the service had not finished.
  Future<void> cancel();
}
