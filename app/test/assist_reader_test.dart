// Replies read aloud through the host's `assist/speak` with `stream`: playback starts at the first chunk `assist/audio` hands over, a
// reading that is stopped (or replaced by another reply) sends `assist/stop`, and a host that answers the whole sound at once is played
// whole. The host is a stand-in on a control link; nothing real is reached.
import 'dart:async';
import 'dart:convert';

import 'package:canoa/desktop/host_control.dart';
import 'package:canoa/desktop/host_tool.dart';
import 'package:canoa/voice/host_speech.dart';
import 'package:canoa/voice/reply_reader.dart';
import 'package:canoa/voice/speech_output.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixtures/fake_voice.dart';

/// A host whose streams give their first chunk at once and the rest when the test lets them.
final class _StreamingHost implements HostLink {
  _StreamingHost({this.whole = false});

  /// Answers `assist/speak` with the whole sound and no stream, as a host that does not stream does.
  final bool whole;

  final asked = <String, List<Map<String, Object?>>>{};
  final _out = StreamController<String>();
  var _next = 0;
  final _taken = <String, int>{};

  /// Held while a stream waits for its second chunk.
  final gate = Completer<void>();

  @override
  Stream<String> get messages => _out.stream;

  void _answer(Object? id, Object? result) => _out.add(jsonEncode({'jsonrpc': '2.0', 'id': id, 'result': result}));

  @override
  Future<void> send(String message) async {
    final request = jsonDecode(message) as Map<String, Object?>;
    final method = request['method'] as String;
    final params = (request['params'] as Map?)?.cast<String, Object?>() ?? const {};
    asked.putIfAbsent(method, () => []).add(params);
    switch (method) {
      case 'assist/speak':
        if (whole) {
          _answer(request['id'], {'audio': base64Encode(utf8.encode('whole ${params['text']}')), 'encoding': 'pcm_s16le', 'rate': 24000, 'channels': 1, 'backend': 'say:piper'});
        } else {
          _answer(request['id'], {'stream': 's${++_next}', 'backend': 'say:piper'});
        }
      case 'assist/audio':
        final stream = params['stream']! as String;
        final taken = _taken[stream] = (_taken[stream] ?? 0) + 1;
        if (taken == 1) {
          _answer(request['id'], {'audio': base64Encode(utf8.encode('first of $stream')), 'encoding': 'pcm_s16le', 'rate': 24000, 'channels': 1, 'done': false});
        } else {
          await gate.future;
          _answer(request['id'], {'audio': base64Encode(utf8.encode('last of $stream')), 'encoding': 'pcm_s16le', 'rate': 24000, 'channels': 1, 'done': true});
        }
      default:
        _answer(request['id'], <String, Object?>{});
    }
  }

  @override
  Future<void> close() async {
    await _out.close();
  }
}

Future<void> _until(bool Function() ready) async {
  for (var i = 0; i < 100 && !ready(); i++) {
    await Future<void>.delayed(const Duration(milliseconds: 10));
  }
}

({ReplyReader reader, FakePlayer player, _StreamingHost host}) _rig({bool whole = false}) {
  final host = _StreamingHost(whole: whole);
  final catalog = HostSpeechCatalog(HostControl.dialing(() async => host));
  final player = FakePlayer();
  final output = catalog.assistOutput;
  final reader = ReplyReader(voice: () async => (output: output, choices: const SpeakChoices()), player: player);
  addTearDown(() {
    if (!host.gate.isCompleted) host.gate.complete();
    reader.dispose();
  });
  return (reader: reader, player: player, host: host);
}

void main() {
  test('playback starts at the first chunk, before the host has made the last', () async {
    final rig = _rig();
    await rig.reader.toggle('a', 'Good morning.');
    await _until(() => rig.player.written.isNotEmpty);
    expect(rig.host.asked['assist/speak']!.single['stream'], true);
    expect(rig.host.asked['assist/speak']!.single['text'], 'Good morning.');
    expect(rig.player.events, ['open 24000', 'write'], reason: 'the first chunk is played while the second is still being made');
    expect(rig.player.written, ['first of s1']);
    expect(rig.reader.busy, isTrue);
    rig.host.gate.complete();
    await _until(() => !rig.reader.busy);
    expect(rig.player.written, ['first of s1', 'last of s1']);
    expect(rig.player.events.last, 'drain');
    expect(rig.host.asked['assist/stop'], isNull, reason: 'a stream that ended is not stopped');
    expect(rig.reader.error, isNull);
  });

  test('Stop ends the reading and tells the host to stop making the sound', () async {
    final rig = _rig();
    await rig.reader.toggle('a', 'Good morning.');
    await _until(() => rig.player.written.isNotEmpty);
    rig.reader.stop();
    await _until(() => rig.host.asked['assist/stop'] != null);
    expect(rig.host.asked['assist/stop']!.single['stream'], 's1');
    expect(rig.player.events.last, 'stop');
    rig.host.gate.complete();
    await _until(() => !rig.reader.busy);
    expect(rig.player.written, ['first of s1'], reason: 'what was made after Stop is never played');
  });

  test('a new reply started while one is read stops the first stream', () async {
    final rig = _rig();
    await rig.reader.toggle('a', 'First reply.');
    await _until(() => rig.player.written.isNotEmpty);
    await rig.reader.toggle('b', 'Second reply.');
    await _until(() => rig.host.asked['assist/stop'] != null);
    expect(rig.host.asked['assist/stop']!.first['stream'], 's1');
    await _until(() => (rig.host.asked['assist/speak']?.length ?? 0) == 2);
    expect(rig.host.asked['assist/speak']!.last['text'], 'Second reply.');
    expect(rig.player.written, containsAll(['first of s1', 'first of s2']));
  });

  test('a host that answers the whole sound at once is played whole', () async {
    final rig = _rig(whole: true);
    await rig.reader.toggle('a', 'Hello there.');
    await _until(() => !rig.reader.busy && rig.player.written.isNotEmpty);
    expect(rig.player.written, ['whole Hello there.']);
    expect(rig.player.events, ['open 24000', 'write', 'drain']);
    expect(rig.host.asked['assist/audio'], isNull);
    expect(rig.reader.error, isNull);
  });
}
