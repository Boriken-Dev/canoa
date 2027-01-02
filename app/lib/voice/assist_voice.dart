import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:material_ui/material_ui.dart';

import '../desktop/kb_offers.dart';
import '../l10n/app_text.dart';
import '../settings/settings_row.dart';
import 'host_speech.dart';
import 'pcm_player.dart';
import 'speech_backend.dart' show SpeechFailure;
import 'speech_output.dart' show PcmFormat;

/// The rate a try of speech to text records at, which the host's `assist/transcribe` is told.
const assistRecordRate = 16000;

/// The two operations this group edits, as `[assist.OPERATION]` names them.
const assistVoiceOperations = ['transcribe', 'speak'];

/// Settings > Voice, the host's half: who turns a whole recording into text and a whole text into sound when the host is asked for
/// either (`assist/transcribe`, `assist/speak`). Each operation has the backend asked first and the ones after it, read from
/// `kb/offers` and written to `[assist.transcribe]` and `[assist.speak]` through `config/change`. A Try speaks a short text, or
/// transcribes a short recording, through the host exactly as another caller's request would be answered.
class AssistVoiceGroup extends StatefulWidget {
  const AssistVoiceGroup({super.key, required this.host, this.player});

  /// The host's channel: `kb/offers`, `config/change`, `assist/transcribe`, `assist/speak`, and the recorder the host catalog holds.
  final HostSpeechCatalog host;

  /// Plays what `assist/speak` answers; null where this build has no way to, which the Try says.
  final PcmPlayer? player;

  @override
  State<AssistVoiceGroup> createState() => _AssistVoiceGroupState();
}

class _AssistVoiceGroupState extends State<AssistVoiceGroup> {
  KbOffers? _offers;
  String? _why;
  String? _saveError;

  late final _sayText = TextEditingController(text: '');
  bool _saying = false;
  bool _playing = false;
  bool _stopped = false;
  String? _said;
  String? _sayError;

  StreamSubscription<Uint8List>? _recording;
  BytesBuilder? _recorded;
  bool _transcribing = false;
  String? _heard;
  String? _hearError;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  @override
  void dispose() {
    _sayText.dispose();
    unawaited(_recording?.cancel());
    super.dispose();
  }

  Future<void> _load() async {
    try {
      final answer = await widget.host.call('kb/offers', const {}, within: const Duration(minutes: 1));
      final offers = KbOffers.parse(answer);
      if (offers != null) widget.host.noteAssistOffers(offers);
      if (!mounted) return;
      setState(() {
        _offers = offers;
        _why = offers == null ? context.t('voice.assist.unknown_answer') : null;
      });
    } on SpeechFailure catch (failure) {
      if (mounted) setState(() => _why = failure.message);
    }
  }

  ({String? use, List<String> fallback}) _held(String operation) {
    final op = _offers?.operation(operation);
    return (use: op?.use, fallback: op?.fallback ?? const <String>[]);
  }

  void _set(String operation, ({String? use, List<String> fallback}) value) {
    unawaited(_write(operation, value));
  }

  Future<void> _write(String operation, ({String? use, List<String> fallback}) value) async {
    final table = <String, Object?>{
      if (value.use != null) 'use': value.use,
      if (value.fallback.isNotEmpty) 'fallback': value.fallback,
    };
    try {
      await widget.host.call('config/change', {
        'ops': [
          {'path': ['assist', operation], 'value': table.isEmpty ? null : table},
        ],
      });
      if (mounted && _saveError != null) setState(() => _saveError = null);
      await _load();
    } on SpeechFailure catch (failure) {
      if (mounted) setState(() => _saveError = failure.message);
    }
  }

  String _label(KbOffer offer) => '${offer.title} (${offer.id})';

  Widget _fallbacks(BuildContext context, String operation, List<KbOffer> offers) {
    final held = _held(operation);
    final taken = {?held.use, ...held.fallback};
    final text = Theme.of(context).textTheme;
    return Wrap(
      spacing: 6,
      runSpacing: 4,
      crossAxisAlignment: WrapCrossAlignment.center,
      children: [
        for (final (at, backend) in held.fallback.indexed)
          Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              if (at > 0)
                IconButton(
                  key: Key('voice-assist-$operation-fallback-$backend-earlier'),
                  tooltip: context.t('kb.earlier'),
                  visualDensity: VisualDensity.compact,
                  iconSize: 16,
                  icon: const Icon(Icons.arrow_back),
                  onPressed: () {
                    final list = [...held.fallback]
                      ..removeAt(at)
                      ..insert(at - 1, backend);
                    _set(operation, (use: held.use, fallback: list));
                  },
                ),
              InputChip(
                key: Key('voice-assist-$operation-fallback-$backend'),
                label: Text(backend),
                visualDensity: VisualDensity.compact,
                onDeleted: () => _set(operation, (use: held.use, fallback: [...held.fallback]..removeAt(at))),
              ),
            ],
          ),
        if (held.fallback.isEmpty) Text(context.t('voice.assist.no_fallback'), style: text.bodySmall),
        if (offers.any((offer) => !taken.contains(offer.id)))
          PopupMenuButton<String>(
            key: Key('voice-assist-$operation-fallback-add'),
            tooltip: context.t('kb.add_fallback'),
            icon: const Icon(Icons.add),
            onSelected: (value) => _set(operation, (use: held.use, fallback: [...held.fallback, value])),
            itemBuilder: (context) => [
              for (final offer in offers)
                if (!taken.contains(offer.id)) PopupMenuItem<String>(value: offer.id, child: Text(_label(offer))),
            ],
          ),
      ],
    );
  }

  Widget _operation(BuildContext context, String operation) {
    final text = Theme.of(context).textTheme;
    final held = _held(operation);
    final listed = _offers?.operation(operation);
    final offers = listed?.offers ?? const <KbOffer>[];
    final use = held.use ?? '';
    final asked = listed == null
        ? null
        : listed.asked.isNotEmpty
        ? context.t('kb.asked', {'order': listed.asked.join(' → ')})
        : context.t('kb.nothing_can', {'why': listed.problem ?? ''});
    return SettingsGroup(
      title: context.t('voice.assist.$operation'),
      children: [
        ChoiceRow<String>(
          title: context.t('kb.asked_first'),
          configKey: ['assist', operation, 'use'],
          description: operation == 'transcribe' ? context.t('voice.assist.transcribe_help') : context.t('voice.assist.speak_help'),
          fieldKey: Key('voice-assist-$operation-use'),
          value: use,
          choices: [
            ('', context.t('voice.assist.automatic')),
            for (final offer in offers) (offer.id, _label(offer)),
            if (use.isNotEmpty && !offers.any((offer) => offer.id == use)) (use, use),
          ],
          onChanged: (id) => _set(operation, (use: id.isEmpty ? null : id, fallback: held.fallback)),
        ),
        SettingsRow(
          key: Key('voice-assist-$operation-fallback'),
          title: context.t('kb.then'),
          configKey: ['assist', operation, 'fallback'],
          below: _fallbacks(context, operation, offers),
        ),
        if (asked != null)
          SettingsRow(
            key: Key('voice-assist-$operation-asked'),
            title: context.t('voice.assist.order'),
            description: asked,
            child: true,
          ),
        if (listed != null && offers.isEmpty)
          Padding(
            padding: const EdgeInsets.symmetric(vertical: 4),
            child: Text(context.t('voice.assist.no_offers'), key: Key('voice-assist-$operation-none'), style: text.bodySmall),
          ),
        operation == 'speak' ? _trySpeak(context) : _tryTranscribe(context),
      ],
    );
  }

  // ---- Try: speak

  Future<void> _speak() async {
    final player = widget.player;
    if (player == null) {
      setState(() => _sayError = context.t('voice.assist.no_player'));
      return;
    }
    final text = _sayText.text.trim().isEmpty ? context.t('voice.assist.sample') : _sayText.text.trim();
    player.unlock();
    setState(() {
      _saying = true;
      _said = null;
      _sayError = null;
    });
    String? stream;
    _stopped = false;
    try {
      // The host answers a stream: playback starts at its first chunk, not when the whole sound is made.
      final started = await widget.host.call('assist/speak', {'text': text, 'stream': true}, within: const Duration(minutes: 3));
      if (!mounted) return;
      stream = started['stream'] is String ? started['stream'] as String : null;
      if (stream == null) throw SpeechFailure(context.t('voice.assist.no_sound'));
      final backend = '${started['backend'] ?? ''}';
      setState(() {
        _saying = false;
        _playing = true;
        _said = context.t('voice.assist.played', {'backend': backend});
      });
      var opened = false;
      while (!_stopped) {
        final chunk = await widget.host.call('assist/audio', {'stream': stream}, within: const Duration(minutes: 3));
        if (!mounted || _stopped) break;
        final audio = chunk['audio'];
        if (audio is String && audio.isNotEmpty) {
          final encoding = chunk['encoding'];
          if (encoding != 'pcm_s16le') {
            throw SpeechFailure(context.t('voice.assist.cannot_play', {'encoding': '$encoding'}));
          }
          if (!opened) {
            await player.open(PcmFormat(rate: chunk['rate'] is int ? chunk['rate'] as int : 24000, channels: chunk['channels'] is int ? chunk['channels'] as int : 1));
            opened = true;
          }
          await player.write(base64Decode(audio));
        }
        if (chunk['error'] is String) throw SpeechFailure(chunk['error'] as String);
        if (chunk['done'] == true) {
          stream = null;
          if (!mounted) return;
          if (!opened) throw SpeechFailure(context.t('voice.assist.no_sound'));
          await player.drain();
          break;
        }
      }
    } on SpeechFailure catch (failure) {
      if (mounted) setState(() => _sayError = failure.message);
    } on Object catch (error) {
      if (mounted) setState(() => _sayError = '$error');
    } finally {
      final open = stream;
      if (open != null) unawaited(widget.host.call('assist/stop', {'stream': open}).then<void>((_) {}, onError: (Object _) {}));
      if (mounted) {
        setState(() {
          _saying = false;
          _playing = false;
        });
      }
    }
  }

  /// Ends the sound being played: what was not played is dropped and the host is told to stop making it.
  void _stopSpeaking() {
    _stopped = true;
    unawaited(widget.player?.stop());
  }

  Widget _trySpeak(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return SettingsRow(
      key: const Key('voice-assist-speak-try'),
      title: context.t('voice.assist.try_speak'),
      description: context.t('voice.assist.try_speak_help'),
      control: _playing
          ? FilledButton.tonal(key: const Key('voice-assist-speak-stop'), onPressed: _stopSpeaking, child: Text(context.t('voice.assist.stop')))
          : OutlinedButton(
              key: const Key('voice-assist-speak-play'),
              onPressed: _saying ? null : () => unawaited(_speak()),
              child: Text(_saying ? context.t('kb.testing') : context.t('kb.test')),
            ),
      below: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          TextField(
            key: const Key('voice-assist-speak-text'),
            controller: _sayText,
            decoration: InputDecoration(isDense: true, border: const OutlineInputBorder(), hintText: context.t('voice.assist.sample')),
          ),
          if (_said case final said?) Padding(padding: const EdgeInsets.only(top: 8), child: Text(said, key: const Key('voice-assist-speak-said'))),
          if (_sayError case final why?)
            Padding(
              padding: const EdgeInsets.only(top: 8),
              child: Text(context.t('kb.test_failed', {'why': why}), key: const Key('voice-assist-speak-error'), style: TextStyle(color: scheme.error)),
            ),
        ],
      ),
    );
  }

  // ---- Try: transcribe

  void _record() {
    final capture = widget.host.capture;
    if (capture == null) {
      setState(() => _hearError = context.t('voice.assist.no_microphone'));
      return;
    }
    final recorded = BytesBuilder(copy: false);
    setState(() {
      _recorded = recorded;
      _heard = null;
      _hearError = null;
    });
    _recording = capture
        .open(rate: assistRecordRate)
        .listen(
          recorded.add,
          onError: (Object error) {
            unawaited(_recording?.cancel());
            _recording = null;
            if (mounted) {
              setState(() {
                _recorded = null;
                _hearError = error is SpeechFailure ? error.message : '$error';
              });
            }
          },
          cancelOnError: true,
        );
  }

  Future<void> _stopAndTranscribe() async {
    final recording = _recording, recorded = _recorded;
    _recording = null;
    await recording?.cancel();
    if (!mounted || recorded == null) return;
    final bytes = recorded.takeBytes();
    if (bytes.isEmpty) {
      setState(() {
        _recorded = null;
        _hearError = context.t('voice.assist.nothing_recorded');
      });
      return;
    }
    setState(() {
      _recorded = null;
      _transcribing = true;
    });
    try {
      final answer = await widget.host.call('assist/transcribe', {
        'audio': base64Encode(bytes),
        'encoding': 'pcm_s16le',
        'rate': assistRecordRate,
        'channels': 1,
      }, within: const Duration(minutes: 5));
      final text = '${answer['text'] ?? ''}'.trim();
      final backend = '${answer['backend'] ?? ''}';
      if (!mounted) return;
      setState(() => _heard = text.isEmpty ? context.t('voice.assist.heard_nothing', {'backend': backend}) : context.t('voice.assist.heard', {'backend': backend, 'text': text}));
    } on SpeechFailure catch (failure) {
      if (mounted) setState(() => _hearError = failure.message);
    } finally {
      if (mounted) setState(() => _transcribing = false);
    }
  }

  Widget _tryTranscribe(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final recording = _recorded != null;
    return SettingsRow(
      key: const Key('voice-assist-transcribe-try'),
      title: context.t('voice.assist.try_transcribe'),
      description: recording ? context.t('voice.assist.recording') : context.t('voice.assist.try_transcribe_help'),
      control: recording
          ? FilledButton.tonal(key: const Key('voice-assist-transcribe-stop'), onPressed: () => unawaited(_stopAndTranscribe()), child: Text(context.t('voice.assist.stop_record')))
          : OutlinedButton(
              key: const Key('voice-assist-transcribe-record'),
              onPressed: _transcribing ? null : _record,
              child: Text(_transcribing ? context.t('kb.testing') : context.t('voice.assist.record')),
            ),
      below: _heard == null && _hearError == null
          ? null
          : Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (_heard case final heard?) Text(heard, key: const Key('voice-assist-transcribe-heard')),
                if (_hearError case final why?)
                  Text(context.t('kb.test_failed', {'why': why}), key: const Key('voice-assist-transcribe-error'), style: TextStyle(color: scheme.error)),
              ],
            ),
    );
  }

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      SettingsGroup(
        title: context.t('voice.assist.title'),
        children: [
          SettingsRow(
            key: const Key('voice-assist-intro'),
            title: context.t('voice.assist.intro_title'),
            description: context.t('voice.assist.intro'),
          ),
          if (_why != null)
            SettingsRow(
              key: const Key('voice-assist-unread'),
              title: context.t('voice.assist.unread', {'why': _why!}),
              child: true,
            ),
          if (_saveError != null)
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 8),
              child: Text(_saveError!, key: const Key('voice-assist-save-error'), style: TextStyle(color: Theme.of(context).colorScheme.error)),
            ),
        ],
      ),
      if (_why == null) for (final operation in assistVoiceOperations) _operation(context, operation),
    ],
  );
}
