import 'dart:async';

import 'package:caney/shell.dart' show confirmRemoval;
import 'package:material_ui/material_ui.dart';

import '../desktop/host_grants.dart';
import '../l10n/app_text.dart';
import '../settings/off_switch.dart';
import '../settings/settings_row.dart';
import '../store/programs_view.dart' show runProgramAction;
import 'host_speech.dart';
import 'provider_form.dart';
import 'speech_backend.dart';

/// Settings > Voice, the speech providers Canoa offers out of the box, which the host of this page or app sets up: a local engine
/// it installs through its Store (the audio is turned into text on the host and goes nowhere else), the model service a Store type runs on the
/// host, the API key of an account the person already has in Canoa, for a service a library describes (named, so they know which
/// key pays), and the named services it can call with a key typed here. Nothing is installed or added until a button is pressed, and each offer says where
/// the audio goes before it is.
class HostOffersGroup extends StatefulWidget {
  const HostOffersGroup({super.key, required this.catalog, required this.chosen, required this.onChosen});

  final HostSpeechCatalog catalog;

  /// The id of the service `[voice] backend` names now.
  final String chosen;

  /// Called with the id of a provider the person just set up from an offer, which becomes the speech service.
  final void Function(String backendId) onChosen;

  @override
  State<HostOffersGroup> createState() => _HostOffersGroupState();
}

class _HostOffersGroupState extends State<HostOffersGroup> {
  final _model = <String, String>{};
  String? _problem;
  String? _busy;
  String? _adding;

  HostSpeechCatalog get _catalog => widget.catalog;

  /// The models dictation can use: a model the host says does something else (a voice, a chat model) is not offered, and one that
  /// says nothing stays.
  List<SpeechChoice> _dictation(SpeechOffer offer) {
    final split = speechModelsFor(offer.models, 'speech_to_text');
    return [...split.offered, ...split.unreported];
  }

  String _modelOf(SpeechOffer offer) => _model[offer.id] ?? offer.defaultModel ?? _dictation(offer).firstOrNull?.id ?? '';

  Future<void> _run(String id, Future<void> Function() work) async {
    setState(() {
      _busy = id;
      _problem = null;
    });
    try {
      await work();
    } on Object catch (error) {
      if (mounted) setState(() => _problem = error is SpeechFailure ? error.message : '$error');
    } finally {
      if (mounted) setState(() => _busy = null);
    }
  }

  /// Installs the engine of [offer] with the chosen model through the host's Store, the person confirming the plan, then makes it a
  /// provider and the speech service. With [again], the copy there is taken away first, which is how another model is chosen.
  Future<void> _install(SpeechOffer offer, {bool again = false}) async {
    final programs = _catalog.programs;
    final store = offer.store;
    if (programs == null || store == null) {
      setState(() => _problem = context.t('voice.host.no_install'));
      return;
    }
    await _run(offer.id, () async {
      await programs.ensure();
      final status = programs.status(store);
      if (status == null) throw SpeechFailure(AppText.current('voice.host.no_store_entry'));
      if (again && status.hasManaged) {
        await programs.remove(store);
      }
      if (!mounted) return;
      final ran = await runProgramAction(context, programs, programs.status(store) ?? status, 'install', channel: _modelOf(offer));
      if (!ran) return;
      final name = await _catalog.enable(offer.id);
      widget.onChosen(hostSpeechId(name));
    });
  }

  Future<void> _enable(SpeechOffer offer) => _run(offer.id, () async {
    final name = await _catalog.enable(offer.id, model: offer.direct ? _modelOf(offer) : null);
    widget.onChosen(hostSpeechId(name));
  });

  /// What the layer that gives the provider [name] is called, when it is not the person's own.
  String? _layerOf(String name) => _catalog.providers.where((p) => p.name == name).firstOrNull?.layer;

  /// Whether the person's canoa.cfg turns the provider [name] off, a table another layer gives.
  bool _isOff(String name) => _catalog.providers.where((p) => p.name == name).firstOrNull?.enabled == false;

  Future<void> _remove(String name) async {
    if (!await confirmRemoval(
      context,
      title: context.t('voice.host.remove_title', {'name': name}),
      action: context.t('common.remove'),
      body: context.t('voice.host.remove_body'),
    )) {
      return;
    }
    if (!mounted) return;
    await _run(name, () => _catalog.remove(name));
  }

  Widget _modelChoice(SpeechOffer offer, {bool enabled = true}) => DropdownButton<String>(
    key: Key('offer-model-${offer.id}'),
    value: _dictation(offer).any((m) => m.id == _modelOf(offer)) ? _modelOf(offer) : null,
    isDense: true,
    isExpanded: true,
    items: [for (final m in _dictation(offer)) DropdownMenuItem(value: m.id, child: Text(m.label, overflow: TextOverflow.ellipsis))],
    onChanged: enabled ? (id) => setState(() => _model[offer.id] = id!) : null,
  );

  Widget _row(SpeechOffer offer) {
    final scheme = Theme.of(context).colorScheme;
    final made = offer.provider;
    final busy = _busy == offer.id;
    final setup = _catalog.may(HostGrants.voiceSetup);
    final installs = _catalog.may(HostGrants.programs);
    final inUse = made != null && widget.chosen == hostSpeechId(made);
    final where = '${context.t(offer.local ? 'voice.host.on_host' : 'voice.host.named_service')}${offer.where}';
    Widget action;
    String? why;
    if (made != null) {
      final off = _isOff(made);
      action = Row(mainAxisSize: MainAxisSize.min, children: [
        if (off)
          const SizedBox.shrink()
        else if (inUse)
          Chip(key: const Key('offer-in-use'), label: Text(context.t('voice.host.in_use')), visualDensity: VisualDensity.compact)
        else
          OutlinedButton(key: Key('offer-use-${offer.id}'), onPressed: () => widget.onChosen(hostSpeechId(made)), child: Text(context.t('voice.host.use_it'))),
        if (_layerOf(made) != null)
          OffSwitch(
            key: Key('offer-off-${offer.id}'),
            on: !off,
            label: context.t('switch.turn', {'name': made}),
            onChanged: busy || !setup ? null : (on) => unawaited(_run(made, () => on ? _catalog.turnOn(made) : _catalog.remove(made))),
          )
        else
          IconButton(
            key: Key('offer-remove-${offer.id}'),
            tooltip: context.t('voice.host.remove_tip', {'name': made}),
            icon: const Icon(Icons.delete_outline),
            onPressed: busy || !setup ? null : () => unawaited(_remove(made)),
          ),
      ]);
    } else if (offer.unavailable != null) {
      why = offer.unavailable;
      action = FilledButton(key: Key('offer-unavailable-${offer.id}'), onPressed: null, child: Text(context.t(offer.account != null ? 'collection.add' : 'voice.stt.set_up')));
    } else if (offer.direct || (offer.local && offer.installed)) {
      why = setup ? null : context.t('voice.host.no_voice_setup');
      action = FilledButton(
        key: Key('offer-enable-${offer.id}'),
        onPressed: busy || !setup ? null : () => unawaited(_enable(offer)),
        child: Text(context.t(offer.account != null ? 'collection.add' : 'voice.stt.set_up')),
      );
    } else if (offer.local) {
      why = !installs
          ? context.t('voice.host.no_programs')
          : !setup
              ? context.t('voice.host.no_voice_setup')
              : null;
      action = FilledButton(
        key: Key('offer-install-${offer.id}'),
        onPressed: busy || why != null ? null : () => unawaited(_install(offer)),
        child: Text(context.t('voice.host.install')),
      );
    } else {
      why = setup ? null : context.t('voice.host.no_voice_setup');
      action = FilledButton(
        key: Key('offer-add-${offer.id}'),
        onPressed: why != null ? null : () => setState(() => _adding = _adding == offer.id ? null : offer.id),
        child: Text(context.t(_adding == offer.id ? 'tasks.close' : 'collection.add')),
      );
    }
    final kind = offer.kind == null ? null : _catalog.types.where((t) => t.id == offer.kind).firstOrNull;
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      SettingsRow(
        key: Key('offer-${offer.id}'),
        title: offer.title,
        description: context.t('voice.host.offer_line', {
          'summary': offer.summary,
          'where': where,
          'licence': offer.license == null ? '' : context.t('voice.host.licence', {'license': offer.license}),
          'installed': offer.installed && offer.version != null ? context.t('voice.host.installed', {'version': offer.version}) : '',
        }),
        control: busy ? const SizedBox.square(dimension: 20, child: CircularProgressIndicator(strokeWidth: 2)) : action,
        below: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          if (offer.models.isNotEmpty && made == null && offer.unavailable == null && (offer.direct || (offer.local && !offer.installed)))
            Row(children: [Text(context.t('voice.host.model_label', {'model': context.t('composer.model')})), Flexible(child: _modelChoice(offer))]),
          if (offer.local && offer.store != null && made != null && offer.models.isNotEmpty && setup && installs)
            Row(children: [
              Text(context.t('voice.host.model_label', {'model': context.t('voice.host.another_model')})),
              Flexible(child: _modelChoice(offer)),
              TextButton(key: Key('offer-switch-${offer.id}'), onPressed: busy ? null : () => unawaited(_install(offer, again: true)), child: Text(context.t('voice.host.install_it'))),
            ]),
          if (made != null)
            if (_layerOf(made) case final layer?)
              Text(context.t('voice.host.layer', {'layer': layer}), key: Key('offer-layer-${offer.id}'), style: TextStyle(color: scheme.onSurfaceVariant)),
          if (why != null) Text(why, key: Key('offer-why-${offer.id}'), style: TextStyle(color: scheme.onSurfaceVariant)),
        ]),
      ),
      if (_adding == offer.id && kind != null && offer.kind != null)
        ProviderSettingsForm(
          key: Key('offer-form-${offer.id}'),
          catalog: _catalog,
          kind: kind,
          name: offer.id,
          saveLabel: context.t('voice.host.add_named', {'title': offer.title}),
          provider: HostSpeechProvider(
            name: offer.id,
            kind: offer.kind!,
            title: offer.title,
            description: offer.summary,
            settings: offer.settings,
            partials: false,
          ),
          onSaved: () => setState(() => _adding = null),
        ),
    ]);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _catalog,
    builder: (context, _) {
      final offers = _catalog.offers;
      if (offers.isEmpty) return const SizedBox.shrink();
      return SettingsGroup(title: context.t('voice.host.offered'), children: [
        for (final offer in offers) _row(offer),
        if (_problem case final problem?)
          Padding(
            padding: const EdgeInsets.all(8),
            child: Text(problem, key: const Key('offer-problem'), style: TextStyle(color: Theme.of(context).colorScheme.error)),
          ),
      ]);
    },
  );
}
