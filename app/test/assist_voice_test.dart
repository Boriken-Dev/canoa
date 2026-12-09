// Settings > Voice, the host's choices: the backend asked first and the ones after it for `transcribe` and `speak`, read from `kb/offers`
// and written to `[assist.transcribe]` and `[assist.speak]`, and a Try of each through `assist/speak` and `assist/transcribe`.
import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/desktop/host_control.dart';
import 'package:canoa/voice/host_speech.dart';
import 'package:canoa/voice/speech_backend.dart' show SpeechFailure;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'fixtures/assist_voice_host.dart';
import 'fixtures/fake_voice.dart';
import 'fixtures/settings_fixture.dart';

/// A microphone that gives two chunks of the recording, then waits for the listener to stop it.
final class _Microphone implements AudioCapture {
  int opened = 0;
  int? rate;
  Object? fails;

  @override
  Stream<Uint8List> open({required int rate}) {
    opened++;
    this.rate = rate;
    late StreamController<Uint8List> out;
    out = StreamController<Uint8List>(
      onListen: () {
        final failure = fails;
        if (failure != null) {
          out.addError(failure);
          return;
        }
        out.add(Uint8List.fromList([1, 2, 3, 4]));
        out.add(Uint8List.fromList([5, 6]));
      },
    );
    return out.stream;
  }
}

/// Lets the stand-in host's answers and the widgets' follow-up work happen.
Future<void> settle(WidgetTester tester) async {
  for (var i = 0; i < 5; i++) {
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
    await tester.pump();
  }
}

Future<({SettingsHarness harness, AssistVoiceHost host, FakePlayer player, _Microphone microphone})> open(
  WidgetTester tester, {
  String config = '',
  AssistVoiceHost? host,
  String? language,
}) async {
  final link = host ?? AssistVoiceHost();
  final microphone = _Microphone();
  final player = FakePlayer();
  final catalog = HostSpeechCatalog(HostControl.dialing(() async => link), capture: microphone);
  await tester.runAsync(catalog.refresh);
  final harness = await openSettings(
    tester,
    config: CanoaConfig.parse(config),
    section: 'voice',
    hostSpeech: catalog,
    pcmPlayer: player,
    language: language,
    size: const Size(1100, 3000),
  );
  await settle(tester);
  return (harness: harness, host: link, player: player, microphone: microphone);
}

void main() {
  testWidgets('the rows show what [assist.speak] and [assist.transcribe] hold, with the order the host would ask in', (tester) async {
    await open(
      tester,
      config: '[assist.speak]\nuse = "openai:work"\nfallback = ["say:piper", "say:system"]\n[assist.transcribe]\nuse = "speech:whisper"\n',
    );
    expect(find.text('Turn speech into text'), findsOneWidget);
    expect(find.text('Read text aloud'), findsOneWidget);
    expect(find.descendant(of: find.byKey(const Key('voice-assist-speak-use')), matching: find.text('OpenAI, account work (openai:work)')), findsOneWidget);
    expect(find.descendant(of: find.byKey(const Key('voice-assist-transcribe-use')), matching: find.text('whisper.cpp (speech:whisper)')), findsOneWidget);
    expect(find.byKey(const Key('voice-assist-speak-fallback-say:piper')), findsOneWidget);
    expect(find.byKey(const Key('voice-assist-speak-fallback-say:system')), findsOneWidget);
    expect(find.text('Asked in this order: say:piper'), findsOneWidget);
  });

  testWidgets('choosing a backend writes `use`, and Automatic takes it out again', (tester) async {
    final rig = await open(tester, config: '[assist.speak]\nuse = "say:piper"\n');
    await choose(tester, 'voice-assist-speak-use', 'OpenAI, account work (openai:work)');
    expect(rig.harness.last.assistOperations['speak']?.use, 'openai:work');
    expect(rig.harness.last.encode(), contains("use = 'openai:work'"));
    await choose(tester, 'voice-assist-speak-use', 'Automatic');
    expect(rig.harness.last.assistOperations['speak'], isNull, reason: 'a table with no `use` and no `fallback` goes');
    expect(rig.harness.last.encode(), isNot(contains('[assist.speak]')));
    // The host is asked what it would ask now, since the file changed.
    expect(rig.host.asked['kb/offers']!.length, greaterThan(1));
  });

  testWidgets('a fallback is added, put earlier and removed, in the order written', (tester) async {
    final rig = await open(tester, config: '[assist.transcribe]\nuse = "speech:whisper"\n');
    await tester.tap(find.byKey(const Key('voice-assist-transcribe-fallback-add')));
    await tester.pumpAndSettle();
    // The menu lists the one other backend; the one asked first is only the dropdown's own value.
    expect(find.text('whisper.cpp (speech:whisper)'), findsOneWidget, reason: 'the one asked first is not offered again');
    await tester.tap(find.text('OpenAI, account work (openai:work)').last);
    await settle(tester);
    expect(rig.harness.last.assistOperations['transcribe']?.fallback, ['openai:work']);
    expect(rig.harness.last.assistOperations['transcribe']?.use, 'speech:whisper');

    await tester.tap(find.byKey(const Key('voice-assist-speak-fallback-add')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Piper (say:piper)').last);
    await settle(tester);
    await tester.tap(find.byKey(const Key('voice-assist-speak-fallback-add')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('OpenAI, account work (openai:work)').last);
    await settle(tester);
    expect(rig.harness.last.assistOperations['speak']?.fallback, ['say:piper', 'openai:work']);

    await tester.tap(find.byKey(const Key('voice-assist-speak-fallback-openai:work-earlier')));
    await settle(tester);
    expect(rig.harness.last.assistOperations['speak']?.fallback, ['openai:work', 'say:piper']);

    tester.widget<InputChip>(find.byKey(const Key('voice-assist-speak-fallback-openai:work'))).onDeleted!();
    await settle(tester);
    expect(rig.harness.last.assistOperations['speak']?.fallback, ['say:piper']);
  });

  testWidgets('Try reading aloud sends the typed text to assist/speak and plays the sound it answers with', (tester) async {
    final rig = await open(tester);
    await tester.enterText(find.byKey(const Key('voice-assist-speak-text')), 'good morning');
    await tester.tap(find.byKey(const Key('voice-assist-speak-play')));
    await settle(tester);
    expect(rig.host.asked['assist/speak']!.single['text'], 'good morning');
    expect(rig.host.asked['assist/speak']!.single['stream'], true, reason: 'playback starts at the first chunk the host has');
    expect(rig.host.asked['assist/audio']!.length, 2, reason: 'a chunk, then the end');
    expect(rig.host.asked['assist/stop'], isNull, reason: 'a sound that ended is not stopped');
    expect(rig.player.events, ['open 24000', 'write', 'drain']);
    expect(rig.player.written, ['sound of good morning']);
    expect(rig.player.unlocks, 1, reason: 'a browser lets a page make a sound only from a press');
    expect(find.text('Spoken by say:piper.'), findsOneWidget);
  });

  testWidgets('Try reading aloud with no text typed says the sample, and a refusal is shown with the host\'s words', (tester) async {
    final rig = await open(tester, host: AssistVoiceHost(speakFails: 'no backend can speak: say:piper is not installed'));
    await tester.tap(find.byKey(const Key('voice-assist-speak-play')));
    await settle(tester);
    expect(rig.host.asked['assist/speak']!.single['text'], 'This is a test of the voice.');
    expect(rig.player.events, isEmpty);
    expect(find.textContaining('It did not work: no backend can speak: say:piper is not installed'), findsOneWidget);
  });

  testWidgets('sound in an encoding the app cannot play is said, not played', (tester) async {
    final rig = await open(tester, host: AssistVoiceHost(encoding: 'mp3'));
    await tester.tap(find.byKey(const Key('voice-assist-speak-play')));
    await settle(tester);
    expect(rig.player.events, isEmpty);
    expect(find.textContaining('mp3'), findsOneWidget);
  });

  testWidgets('Try speech to text records until stopped and shows what assist/transcribe heard', (tester) async {
    final rig = await open(tester);
    await tester.tap(find.byKey(const Key('voice-assist-transcribe-record')));
    await settle(tester);
    expect(rig.microphone.rate, 16000);
    expect(find.text('Recording. Say something, then stop'), findsOneWidget);
    await tester.tap(find.byKey(const Key('voice-assist-transcribe-stop')));
    await settle(tester);
    final sent = rig.host.asked['assist/transcribe']!.single;
    expect(base64Decode(sent['audio']! as String), [1, 2, 3, 4, 5, 6]);
    expect(sent['encoding'], 'pcm_s16le');
    expect(sent['rate'], 16000);
    expect(sent['channels'], 1);
    expect(find.text('Heard by speech:whisper: hello there'), findsOneWidget);
  });

  testWidgets('a transcription the host refuses, and a microphone that cannot open, are shown', (tester) async {
    final refused = await open(tester, host: AssistVoiceHost(transcribeFails: 'no backend can transcribe'));
    await tester.tap(find.byKey(const Key('voice-assist-transcribe-record')));
    await settle(tester);
    await tester.tap(find.byKey(const Key('voice-assist-transcribe-stop')));
    await settle(tester);
    expect(refused.host.asked['assist/transcribe'], isNotNull);
    expect(find.textContaining('It did not work: no backend can transcribe'), findsOneWidget);

    final deaf = await open(tester);
    deaf.microphone.fails = const SpeechFailure('The microphone is not allowed for this app.');
    await tester.tap(find.byKey(const Key('voice-assist-transcribe-record')));
    await settle(tester);
    expect(deaf.host.asked['assist/transcribe'], isNull);
    expect(find.textContaining('The microphone is not allowed for this app.'), findsOneWidget);
  });

  testWidgets('a host that cannot list the offers says why, and the rows are not drawn', (tester) async {
    await open(tester, host: AssistVoiceHost(offers: false));
    expect(find.textContaining('This key has no accounts grant'), findsOneWidget);
    expect(find.byKey(const Key('voice-assist-speak-use')), findsNothing);
  });

  testWidgets('in Spanish, the rows and the Try are in Spanish', (tester) async {
    await open(tester, language: 'es');
    expect(find.text('Convertir voz en texto'), findsOneWidget);
    expect(find.text('Leer texto en voz alta'), findsOneWidget);
    expect(find.text('Probar voz a texto'), findsOneWidget);
    expect(find.text('Grabar'), findsOneWidget);
    expect(find.text('Probar la lectura en voz alta'), findsOneWidget);
  });
}
