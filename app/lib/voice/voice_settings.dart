import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../config/canoa_config.dart';
import '../l10n/app_text.dart';
import '../settings/settings_controller.dart';
import '../settings/settings_row.dart';
import 'assist_voice.dart';
import 'host_offers.dart';
import 'pcm_player.dart' show PcmPlayer;
import 'host_speech.dart';
import 'host_speech_settings.dart';
import 'outputs.dart';
import 'read_aloud_settings.dart';
import 'reply_reader.dart';
import 'speech_backend.dart';

/// Settings > Voice: where speech is turned into text, said before anything is recorded, and a short test of the microphone.
class VoiceSection extends StatefulWidget {
  const VoiceSection({super.key, required this.controller, required this.backends, this.host, this.outputs, this.reader, this.player});

  final SettingsController controller;

  /// The speech services this build has; none says "No speech service here".
  final List<SpeechBackend> backends;

  /// The speech providers of the host this app reaches, offered beside [backends]; null when there is no host to ask.
  final HostSpeechCatalog? host;

  /// The voices replies are read aloud with, shown as their own group; null leaves it out.
  final VoiceOutputs? outputs;

  /// What reads the sample of a voice.
  final ReplyReader? reader;

  /// What plays the sound the host's `assist/speak` answers with, for the Try of the host's choices.
  final PcmPlayer? player;

  @override
  State<VoiceSection> createState() => _VoiceSectionState();
}

/// The choice that clears a key, so the service's own default applies.
const _own = '';

class _Choices {
  const _Choices(this.models, this.languages, this.devices);
  final List<SpeechChoice> models, languages, devices;
}

class _VoiceSectionState extends State<VoiceSection> {
  SpeechBackend? _loadedFor;
  Future<_Choices>? _choices;
  late final _accent = TextEditingController(text: widget.controller.config.voice.profile.accent ?? '');
  late final _vocabulary = TextEditingController(text: widget.controller.config.voice.profile.vocabulary.join(', '));

  @override
  void dispose() {
    _accent.dispose();
    _vocabulary.dispose();
    super.dispose();
  }

  void _profile(VoiceProfile Function(VoiceProfile) change) => _set((v) => v.copyWith(profile: change(v.profile)));

  List<SpeechBackend> get _all => [...widget.backends, ...?widget.host?.backends];

  SpeechBackend? _backend(VoiceSettings voice) =>
      resolveSpeech(voice.backend, widget.backends, widget.host?.backends ?? const []);

  /// The host's own providers and the offers Canoa makes, as one group; a provider the person sets up from an offer becomes the
  /// speech service.
  Widget _hostGroups(HostSpeechCatalog host, VoiceSettings voice) => Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
    HostOffersGroup(
      catalog: host,
      chosen: _backend(voice)?.id ?? voice.backend,
      onChosen: (id) => _set((v) => v.copyWith(backend: id, clearModel: true, clearLanguage: true, clearDevice: true)),
    ),
    HostProvidersGroup(catalog: host),
    AssistVoiceGroup(controller: widget.controller, host: host, player: widget.player),
  ]);

  Future<_Choices> _load(SpeechBackend backend) async =>
      _Choices(await backend.models(), await backend.languages(), await backend.devices());

  void _reload(SpeechBackend backend) {
    final next = _load(backend);
    setState(() {
      _choices = next;
    });
  }

  void _set(VoiceSettings Function(VoiceSettings) change) =>
      widget.controller.change((c) => c.copyWith(voice: change(c.voice)));

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([widget.controller, ?widget.host]),
    builder: (context, _) {
      final voice = widget.controller.config.voice;
      final host = widget.host;
      if (_all.isEmpty) {
        return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          _NoSpeechService(host: host != null),
          if (widget.outputs case final outputs?) ReadAloudGroup(controller: widget.controller, outputs: outputs, reader: widget.reader),
          if (host != null) _hostGroups(host, voice),
        ]);
      }
      final backend = _backend(voice);
      if (backend != null && !identical(backend, _loadedFor)) {
        _loadedFor = backend;
        _choices = _load(backend);
      }
      return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        SettingsGroup(title: context.t('voice.stt.title'), children: [
          ChoiceRow<String>(
            title: context.t('voice.stt.service'),
            configKey: const ['voice', 'backend'],
            description: context.t('voice.stt.service_help'),
            fieldKey: const Key('voice-backend'),
            value: backend?.id ?? voice.backend,
            choices: [
              for (final each in _all) (each.id, each.name),
              if (backend == null) (voice.backend, context.t('voice.not_available_here', {'name': voice.backend})),
            ],
            // The microphone stays off while the choice is made; a choice never starts a capture.
            onChanged: (id) => _set((v) => v.copyWith(backend: id, clearModel: true, clearLanguage: true, clearDevice: true)),
          ),
          if (backend == null)
            SettingsRow(
              title: context.t('voice.stt.unavailable_title'),
              description: context.t('voice.stt.unavailable_body'),
              child: true,
            )
          else ...[
            SettingsRow(
              key: const Key('voice-where'),
              title: context.t('voice.stt.where_title'),
              description: context.t('voice.stt.where_line', {'place': backend.where.place.label, 'words': backend.where.words}),
              child: true,
            ),
            if (backend.where.endpoint case final endpoint?)
              SettingsRow(
                key: const Key('voice-endpoint'),
                title: context.t('voice.stt.endpoint'),
                description: endpoint,
                child: true,
                machine: true,
              ),
            SettingsRow(
              key: const Key('voice-privacy'),
              title: context.t('voice.stt.privacy_title'),
              description: '${context.t(switch (backend.where.leaves) {
                AudioLeaves.no => 'voice.stt.leaves_no',
                AudioLeaves.maybe => 'voice.stt.leaves_maybe',
                AudioLeaves.yes => 'voice.stt.leaves_yes',
              })} ${context.t('voice.stt.privacy_tail')}',
              child: true,
            ),
          ],
        ]),
        if (backend != null)
          FutureBuilder<_Choices>(
            future: _choices,
            builder: (context, snapshot) {
              final choices = snapshot.data ?? const _Choices([], [], []);
              return SettingsGroup(title: context.t('voice.stt.input'), children: [
                if (choices.models.length > 1)
                  ChoiceRow<String>(
                    title: context.t('composer.model'),
                    configKey: const ['voice', 'model'],
                    fieldKey: const Key('voice-model'),
                    value: choices.models.any((m) => m.id == voice.model) ? voice.model! : _own,
                    choices: [(_own, context.t('voice.stt.own_choice')), for (final m in choices.models) (m.id, m.label)],
                    onChanged: (id) => _set((v) => id == _own ? v.copyWith(clearModel: true) : v.copyWith(model: id)),
                  ),
                ChoiceRow<String>(
                  title: context.t('voice.stt.device'),
                  configKey: const ['voice', 'device'],
                  description: choices.devices.isEmpty ? context.t('voice.stt.device_help') : null,
                  fieldKey: const Key('voice-device'),
                  value: choices.devices.any((d) => d.id == voice.device) ? voice.device! : _own,
                  enabled: choices.devices.isNotEmpty,
                  choices: [(_own, context.t('voice.stt.device_default')), for (final d in choices.devices) (d.id, d.label)],
                  onChanged: (id) => _set((v) => id == _own ? v.copyWith(clearDevice: true) : v.copyWith(device: id)),
                ),
                ChoiceRow<String>(
                  title: context.t('settings.language'),
                  configKey: const ['voice', 'language'],
                  description: context.t('voice.stt.language_help'),
                  fieldKey: const Key('voice-language'),
                  value: choices.languages.any((l) => l.id == voice.language) ? voice.language! : _own,
                  choices: [(_own, context.t('voice.assist.automatic')), for (final l in choices.languages) (l.id, l.label)],
                  onChanged: (id) => _set((v) => id == _own ? v.copyWith(clearLanguage: true) : v.copyWith(language: id)),
                ),
                ChoiceRow<DictationMode>(
                  title: context.t('voice.stt.dictation'),
                  configKey: const ['voice', 'mode'],
                  description: context.t('voice.stt.dictation_help'),
                  fieldKey: const Key('voice-mode'),
                  value: voice.mode,
                  choices: [(DictationMode.toggle, context.t('voice.stt.mode_toggle')), (DictationMode.hold, context.t('voice.stt.mode_hold'))],
                  onChanged: (mode) => _set((v) => v.copyWith(mode: mode)),
                ),
                MicrophoneTest(
                  key: ValueKey(backend.id),
                  backend: backend,
                  device: voice.device,
                  language: voice.language,
                  model: voice.model,
                  profile: voice.profile,
                  onDone: () => _reload(backend),
                ),
              ]);
            },
          ),
        if (backend != null)
          SettingsGroup(title: context.t('voice.stt.your_voice'), children: [
            SettingsRow(
              key: const Key('voice-profile-note'),
              title: context.t('voice.stt.told'),
              description: context.t('voice.stt.told_help'),
              child: true,
            ),
            ChoiceRow<String>(
              title: context.t('settings.section.voice'),
              configKey: const ['voice', 'voice'],
              fieldKey: const Key('voice-profile-voice'),
              value: voice.profile.voice ?? _own,
              choices: [
                (_own, context.t('voice.stt.not_said')),
                for (final each in _voices) (each, each),
                if (voice.profile.voice != null && !_voices.contains(voice.profile.voice)) (voice.profile.voice!, voice.profile.voice!),
              ],
              onChanged: (id) => _profile((p) => id == _own ? p.copyWith(clearVoice: true) : p.copyWith(voice: id)),
            ),
            SettingsRow(
              title: context.t('voice.stt.accent'),
              configKey: const ['voice', 'accent'],
              description: context.t('voice.stt.accent_help'),
              below: TextField(
                key: const Key('voice-profile-accent'),
                controller: _accent,
                decoration: const InputDecoration(isDense: true, border: OutlineInputBorder()),
                onChanged: (text) => _profile((p) => text.trim().isEmpty ? p.copyWith(clearAccent: true) : p.copyWith(accent: text.trim())),
              ),
            ),
            SettingsRow(
              title: context.t('voice.stt.words'),
              configKey: const ['voice', 'vocabulary'],
              description: context.t('voice.stt.words_help'),
              below: TextField(
                key: const Key('voice-profile-vocabulary'),
                controller: _vocabulary,
                decoration: const InputDecoration(isDense: true, border: OutlineInputBorder()),
                onChanged: (text) => _profile((p) => p.copyWith(vocabulary: [
                  for (final word in text.split(',')) if (word.trim().isNotEmpty) word.trim(),
                ])),
              ),
            ),
          ]),
        if (widget.outputs case final outputs?) ReadAloudGroup(controller: widget.controller, outputs: outputs, reader: widget.reader),
        if (host != null) _hostGroups(host, voice),
      ]);
    },
  );
}

/// The voices offered by name; a profile written in canoa.cfg may hold another word, which is kept and shown.
const _voices = ['female', 'male'];

/// What Voice says when this build has no speech service, with what would give it one.
class _NoSpeechService extends StatelessWidget {
  const _NoSpeechService({this.host = false});

  /// Whether the host of this page or app can run a speech provider, which is offered below.
  final bool host;

  @override
  Widget build(BuildContext context) => SettingsGroup(title: context.t('voice.stt.title'), children: [
    SettingsRow(
      key: const Key('voice-none'),
      title: context.t('voice.stt.none_title'),
      description: context.t(host ? 'voice.stt.none_host' : 'voice.stt.none_local'),
      control: host
          ? null
          : TextButton(
              key: const Key('voice-setup'),
              onPressed: () => showDialog<void>(
                context: context,
                builder: (context) => AlertDialog(
                  title: Text(context.t('voice.stt.setup_title')),
                  content: Text(context.t('voice.stt.setup_body')),
                  actions: [TextButton(onPressed: () => Navigator.of(context).pop(), child: Text(context.t('tasks.close')))],
                ),
              ),
              child: Text(context.t('voice.stt.set_up')),
            ),
    ),
  ]);
}

/// A short test: the microphone opens when Test is pressed, shows its level and what the service heard, and closes when it is
/// stopped, when the service ends it or when the page goes away.
class MicrophoneTest extends StatefulWidget {
  const MicrophoneTest({super.key, required this.backend, this.device, this.language, this.model, this.profile, this.onDone});

  final SpeechBackend backend;
  final String? device, language, model;
  final VoiceProfile? profile;

  /// Called when a test ends, for the page to read again what the backend now knows.
  final VoidCallback? onDone;

  @override
  State<MicrophoneTest> createState() => _MicrophoneTestState();
}

class _MicrophoneTestState extends State<MicrophoneTest> {
  StreamSubscription<Transcript>? _heard;
  StreamSubscription<double>? _levels;
  double _level = 0;
  String _text = '';
  String? _problem;

  bool get _running => _heard != null;

  void _start() {
    setState(() {
      _text = '';
      _problem = null;
      _level = 0;
    });
    _levels = widget.backend.levels.listen((level) {
      if (mounted) setState(() => _level = level);
    });
    _heard = widget.backend
        .start(device: widget.device, language: widget.language, model: widget.model, profile: widget.profile)
        .listen(
          (transcript) {
            if (mounted) setState(() => _text = transcript.text);
          },
          onError: (Object error) {
            if (mounted) setState(() => _problem = error is SpeechFailure ? error.message : AppText.current('speech.fail_service'));
          },
          onDone: _ended,
          cancelOnError: false,
        );
  }

  void _ended() {
    unawaited(_levels?.cancel());
    _levels = null;
    _heard = null;
    if (!mounted) return;
    setState(() => _level = 0);
    widget.onDone?.call();
  }

  Future<void> _stop() => widget.backend.stop();

  @override
  void dispose() {
    if (_running) unawaited(widget.backend.cancel());
    unawaited(_heard?.cancel());
    unawaited(_levels?.cancel());
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return SettingsRow(
      title: context.t('voice.stt.mic_title'),
      description: context.t(_running ? 'voice.stt.mic_listening' : 'voice.stt.mic_idle'),
      control: _running
          ? FilledButton.tonal(key: const Key('voice-test-stop'), onPressed: _stop, child: Text(context.t('voice.assist.stop')))
          : OutlinedButton(key: const Key('voice-test'), onPressed: _start, child: Text(context.t('kb.test'))),
      below: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        ClipRRect(
          borderRadius: BorderRadius.circular(4),
          child: LinearProgressIndicator(
            key: const Key('voice-level'),
            value: _level,
            minHeight: 8,
            semanticsLabel: context.t('voice.stt.mic_level'),
            semanticsValue: '${(_level * 100).round()}%',
          ),
        ),
        if (_text.isNotEmpty)
          Padding(padding: const EdgeInsets.only(top: 8), child: Text(_text, key: const Key('voice-heard'))),
        if (_problem case final problem?)
          Padding(
            padding: const EdgeInsets.only(top: 8),
            child: Text(problem, key: const Key('voice-test-error'), style: TextStyle(color: scheme.error)),
          ),
      ]),
    );
  }
}
