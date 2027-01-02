// A host's control channel for the voice choices of Settings > Voice: `kb/offers` with the two voice operations, and `assist/speak` and
// `assist/transcribe` as the real host answers them (base64 audio in, base64 audio out), keeping what it was asked.
import 'dart:async';
import 'dart:convert';

import 'package:canoa/desktop/host_tool.dart';

/// The operations `kb/offers` lists for the voice page: speech to text and reading aloud, each with what offers it.
Map<String, Object?> assistVoiceOffers({
  List<String> askedSpeak = const ['say:piper'],
  List<String> askedTranscribe = const ['speech:whisper'],
  String? speakUse,
  List<String> speakFallback = const [],
  String? transcribeUse,
  List<String> transcribeFallback = const [],
}) => {
  'operations': [
    {
      'id': 'transcribe',
      'title': 'Turn speech into text',
      'capability': 'speech_to_text',
      'use': transcribeUse,
      'fallback': transcribeFallback,
      'asked': askedTranscribe,
      'offers': [
        {'id': 'speech:whisper', 'title': 'whisper.cpp', 'kind': 'server', 'location': 'The audio stays on this host.'},
        {'id': 'openai:work', 'title': 'OpenAI, account work', 'kind': 'account', 'location': 'The audio goes to OpenAI.', 'address': 'https://api.openai.com/v1'},
      ],
    },
    {
      'id': 'speak',
      'title': 'Read text aloud',
      'capability': 'text_to_speech',
      'use': speakUse,
      'fallback': speakFallback,
      'asked': askedSpeak,
      'offers': [
        {'id': 'say:piper', 'title': 'Piper', 'kind': 'server', 'location': 'The text stays on this host.'},
        {'id': 'openai:work', 'title': 'OpenAI, account work', 'kind': 'account', 'location': 'The text goes to OpenAI.', 'address': 'https://api.openai.com/v1'},
        {'id': 'say:system', 'title': 'The operating system', 'kind': 'server', 'location': 'The text stays on this computer.'},
      ],
    },
  ],
  'harnesses': <Object?>[],
  'providers': <Object?>[],
  'pool': {'idle_seconds': 120, 'max_sessions': 2},
};

final class AssistVoiceHost implements HostLink {
  AssistVoiceHost({
    this.speakFails,
    this.transcribeFails,
    this.offers = true,
    this.encoding = 'pcm_s16le',
    this.speakUse,
    List<String> speakFallback = const [],
    this.transcribeUse,
    List<String> transcribeFallback = const [],
  }) : speakFallback = [...speakFallback],
       transcribeFallback = [...transcribeFallback];

  /// A refusal `assist/speak` answers with, when set.
  String? speakFails;
  String? transcribeFails;

  /// Current `[assist.speak]` and `[assist.transcribe]` choices on this stand-in host, updated by `config/change`.
  String? speakUse, transcribeUse;
  List<String> speakFallback, transcribeFallback;

  /// Whether `kb/offers` is answered.
  final bool offers;

  /// What `assist/speak` says its sound is in.
  final String encoding;

  /// What the page asked, by method.
  final asked = <String, List<Map<String, Object?>>>{};

  /// The text of the stream open, until its one chunk is read.
  final pending = <String, String>{};
  final _out = StreamController<String>();

  @override
  Stream<String> get messages => _out.stream;

  @override
  Future<void> send(String message) async {
    final request = jsonDecode(message) as Map<String, Object?>;
    final method = request['method'] as String;
    final params = (request['params'] as Map?)?.cast<String, Object?>() ?? const {};
    asked.putIfAbsent(method, () => []).add(params);
    Object? result;
    String? refusal;
    switch (method) {
      case 'kb/offers':
        if (offers) {
          result = assistVoiceOffers(
            speakUse: speakUse,
            speakFallback: speakFallback,
            transcribeUse: transcribeUse,
            transcribeFallback: transcribeFallback,
          );
        } else {
          refusal = 'This key has no accounts grant';
        }
      case 'config/change':
        for (final op in (params['ops'] as List<Object?>? ?? const []).whereType<Map>()) {
          final path = (op['path'] as List<Object?>? ?? const []).map((each) => '$each').toList();
          if (path.length == 2 && path[0] == 'assist') {
            final value = op['value'];
            final use = value is Map && value['use'] is String ? value['use'] as String : null;
            final fallback = value is Map && value['fallback'] is List ? [for (final each in value['fallback'] as List) '$each'] : <String>[];
            if (path[1] == 'speak') {
              speakUse = use;
              speakFallback = fallback;
            } else if (path[1] == 'transcribe') {
              transcribeUse = use;
              transcribeFallback = fallback;
            }
          }
        }
        result = {'revision': 'r1', 'restart': true};
      case 'speech/providers':
        result = {'types': <Object?>[], 'providers': <Object?>[]};
      case 'speech/offers':
        result = {'offers': <Object?>[]};
      case 'assist/speak':
        refusal = speakFails;
        // A stream: the sound is read with `assist/audio`, one chunk and then the end.
        pending['s1'] = 'sound of ${params['text']}';
        result = {'stream': 's1', 'backend': 'say:piper'};
      case 'assist/audio':
        final text = pending['s1'];
        if (text == null) {
          result = {'audio': '', 'encoding': '', 'rate': 0, 'channels': 0, 'done': true};
        } else {
          pending.remove('s1');
          result = {'audio': base64Encode(utf8.encode(text)), 'encoding': encoding, 'rate': 24000, 'channels': 1, 'done': false};
        }
      case 'assist/stop':
        pending.clear();
        result = <String, Object?>{};
      case 'assist/transcribe':
        refusal = transcribeFails;
        result = {'text': 'hello there', 'backend': 'speech:whisper'};
      default:
        refusal = 'no';
    }
    _out.add(
      jsonEncode({
        'jsonrpc': '2.0',
        'id': request['id'],
        if (refusal == null) 'result': result else 'error': {'code': -32000, 'message': refusal},
      }),
    );
  }

  @override
  Future<void> close() async {
    await _out.close();
  }
}
