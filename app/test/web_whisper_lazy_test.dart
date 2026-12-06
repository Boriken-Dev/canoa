import 'dart:async';

import 'package:canoa/voice/speech_backend.dart';
import 'package:canoa/voice/web_whisper_info.dart';
import 'package:canoa/voice/web_whisper_lazy.dart';
import 'package:flutter_test/flutter_test.dart';

final class _Real implements SpeechBackend {
  var started = 0;
  var stopped = 0;
  var cancelled = 0;
  final levelsOut = StreamController<double>.broadcast();

  @override
  String get id => 'real';
  @override
  String get name => 'real';
  @override
  SpeechWhere get where => throw UnimplementedError();
  @override
  Future<List<SpeechChoice>> models() async => const [SpeechChoice('base', 'Base')];
  @override
  Future<List<SpeechChoice>> languages() async => const [];
  @override
  Future<List<SpeechChoice>> devices() async => const [];
  @override
  Stream<double> get levels => levelsOut.stream;
  @override
  Stream<Transcript> start({String? device, String? language, String? model, VoiceProfile? profile}) {
    started++;
    return Stream.value(Transcript('hello', isFinal: true, frontMatter: {'model': ?model}));
  }

  @override
  Future<void> stop() async => stopped++;
  @override
  Future<void> cancel() async => cancelled++;
}

void main() {
  test('what Settings shows is known before the library is loaded', () {
    var loads = 0;
    final whisper = LazyWebWhisper(() async {
      loads++;
      return _Real();
    });
    expect(whisper.id, webWhisperId);
    expect(whisper.name, webWhisperName);
    expect(whisper.where.leaves, AudioLeaves.no);
    expect(loads, 0);
  });

  test('the library is loaded once, by the first thing that needs the service, and a dictation runs through it', () async {
    var loads = 0;
    final real = _Real();
    final whisper = LazyWebWhisper(() async {
      loads++;
      return real;
    });
    expect((await whisper.models()).single.id, 'base');
    final heard = await whisper.start(model: 'base').toList();
    expect(heard.single.text, 'hello');
    expect(heard.single.frontMatter, {'model': 'base'});
    await whisper.stop();
    expect((loads, real.started, real.stopped), (1, 1, 1));
  });

  test('a cancel while the library is loading ends the dictation before the microphone opens', () async {
    final loading = Completer<_Real>();
    final real = _Real();
    final whisper = LazyWebWhisper(() => loading.future);
    final heard = whisper.start().toList();
    await whisper.cancel();
    loading.complete(real);
    expect(await heard, isEmpty);
    expect(real.started, 0);
  });

  test('a load that failed is tried again by the next dictation', () async {
    var attempts = 0;
    final real = _Real();
    final whisper = LazyWebWhisper(() async {
      if (++attempts == 1) throw StateError('offline');
      return real;
    });
    await expectLater(whisper.start().toList(), throwsStateError);
    expect((await whisper.start().toList()).single.text, 'hello');
    expect(attempts, 2);
  });
}
