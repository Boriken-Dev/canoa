import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'host_speech_output.dart' show HostCall;
import 'speech_backend.dart' show SpeechFailure;
import 'speech_output.dart';

/// The id `[voice.speak] output` never holds: reading aloud goes through the host's `assist/speak` when Settings > Voice names a backend
/// for it and the person chose no voice of this app or page.
const assistOutputId = 'assist';

/// Reading aloud through the host's `assist/speak` with `stream`: each text is one stream the host makes as it goes, played from its
/// first chunk (`assist/audio`) and ended with `assist/stop` when the reading is stopped. The backend is the one `[assist.speak]` names,
/// then its fallbacks; a host that answers the whole sound at once is played whole.
final class AssistSpeechOutput implements SpeechOutput {
  AssistSpeechOutput(this._call);

  final HostCall _call;

  @override
  String get id => assistOutputId;

  @override
  String get name => 'The host (assist)';

  @override
  OutputWhere get where => const OutputWhere(
    leaves: TextLeaves.maybe,
    words: 'The text goes to your host, which hands it to the backend you chose for reading aloud in Settings, under Voice.',
  );

  @override
  List<OutputChoice> get models => const [];

  @override
  String? get defaultModel => null;

  @override
  List<OutputChoice> get styles => const [];

  @override
  SpeedRange? get speed => null;

  @override
  Set<String> get uses => const {};

  @override
  Future<List<OutputVoice>> voices({String? language}) async => const [];

  @override
  String? get voicesProblem => null;

  @override
  SpeechUtterance speak(String text, {SpeakChoices choices = const SpeakChoices()}) => _AssistUtterance(_call, text, choices);
}

final class _AssistUtterance implements SpeechUtterance {
  _AssistUtterance(this._call, this._said, this._choices) {
    _format.future.ignore();
    _done.future.ignore();
    unawaited(_run());
  }

  final HostCall _call;
  final String _said;
  final SpeakChoices _choices;

  final _out = StreamController<Uint8List>();
  final _format = Completer<PcmFormat?>();
  final _done = Completer<void>();
  String? _stream;
  bool _stopped = false;

  @override
  Future<PcmFormat?> get format => _format.future;

  @override
  Stream<Uint8List> get audio => _out.stream;

  @override
  Future<void> get done => _done.future;

  /// Hands one piece of sound on; the first one tells the player its format. Throws when the sound is in a form this app cannot play.
  void _piece(Map<String, Object?> piece) {
    final audio = piece['audio'];
    if (audio is! String || audio.isEmpty) return;
    final encoding = piece['encoding'];
    if (encoding != 'pcm_s16le') throw SpeechFailure('The host answered sound in $encoding, which this app cannot play.');
    if (!_format.isCompleted) {
      final rate = piece['rate'], channels = piece['channels'];
      _format.complete(PcmFormat(rate: rate is int ? rate : 24000, channels: channels is int ? channels : 1));
    }
    if (!_out.isClosed && !_stopped) _out.add(base64Decode(audio));
  }

  Future<void> _run() async {
    try {
      final started = await _call('assist/speak', {
        'text': _said,
        'stream': true,
        if (_choices.voice != null) 'voice': _choices.voice,
        if (_choices.model != null) 'model': _choices.model,
        if (_choices.style != null) 'style': _choices.style,
        if (_choices.speed != null) 'speed': _choices.speed,
        if (_choices.language != null) 'language': _choices.language,
      });
      final stream = started['stream'];
      if (stream is! String) {
        // A host that makes the whole sound before it answers: it is the one piece.
        if (started['audio'] is! String || (started['audio']! as String).isEmpty) throw const SpeechFailure('The host answered no sound.');
        _piece(started);
        await _finish();
        return;
      }
      _stream = stream;
      if (_stopped) {
        await _stopAtHost();
        return;
      }
      while (!_stopped) {
        // A player that is behind holds this back, which holds the host back at its own buffer.
        // Before the first chunk nobody listens yet: the format that tells the reader to listen is that chunk's.
        while (_format.isCompleted && _out.isPaused && !_stopped) {
          await Future<void>.delayed(const Duration(milliseconds: 40));
        }
        if (_stopped) break;
        final chunk = await _call('assist/audio', {'stream': stream});
        _piece(chunk);
        final why = chunk['error'];
        if (why is String) throw SpeechFailure(why);
        // A stream that is over, whether it finished or failed, is not stopped.
        if (chunk['done'] == true) {
          _stream = null;
          break;
        }
      }
      await _finish();
    } on SpeechFailure catch (failure) {
      await _fail(failure);
    } on FormatException {
      await _fail(const SpeechFailure('The host answered audio that could not be read.'));
    } on Object {
      await _fail(const SpeechFailure('The host could not read the text aloud.'));
    }
  }

  Future<void> _finish() async {
    if (!_format.isCompleted) _format.complete(null);
    if (!_out.isClosed) unawaited(_out.close());
    if (!_done.isCompleted) _done.complete();
  }

  Future<void> _fail(SpeechFailure failure) async {
    if (!_format.isCompleted) _format.completeError(failure);
    if (!_out.isClosed) {
      _out.addError(failure);
      unawaited(_out.close());
    }
    if (!_done.isCompleted) _done.completeError(failure);
    await _stopAtHost();
  }

  Future<void> _stopAtHost() async {
    final stream = _stream;
    _stream = null;
    if (stream == null) return;
    try {
      await _call('assist/stop', {'stream': stream});
    } on SpeechFailure {
      // The host has already ended it.
    }
  }

  @override
  Future<void> stop() async {
    if (_stopped) return;
    _stopped = true;
    await _stopAtHost();
    await _finish();
  }
}
