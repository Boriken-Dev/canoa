import 'package:caney/shell.dart' show confirmRemoval;
import 'package:material_ui/material_ui.dart';

import '../l10n/app_text.dart';
import '../settings/off_switch.dart';
import '../settings/settings_row.dart';
import 'host_speech.dart';
import 'provider_form.dart';

/// Settings > Voice, the host's part: the speech providers its canoa.cfg defines, each with its settings drawn from the form its
/// kind declares, and a way to add one. A provider is a program the host runs or an address it sends audio to, which the person
/// names: the host runs and calls what they say.
class HostProvidersGroup extends StatefulWidget {
  const HostProvidersGroup({super.key, required this.catalog});

  final HostSpeechCatalog catalog;

  @override
  State<HostProvidersGroup> createState() => _HostProvidersGroupState();
}

class _HostProvidersGroupState extends State<HostProvidersGroup> {
  String? _editing;
  SpeechKind? _newKind;
  final _newName = TextEditingController();
  String? _problem;

  @override
  void initState() {
    super.initState();
    widget.catalog.refresh();
  }

  @override
  void dispose() {
    _newName.dispose();
    super.dispose();
  }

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
    try {
      await widget.catalog.remove(name);
      if (mounted) setState(() => _editing = _editing == name ? null : _editing);
    } on Object catch (error) {
      if (mounted) setState(() => _problem = error.toString());
    }
  }

  /// Turns off a table only a lower layer gives (the host writes `enabled = false` in the person's own file and leaves the other alone),
  /// or on again (the host takes that key out).
  Future<void> _turn(String name, {required bool on}) async {
    try {
      await (on ? widget.catalog.turnOn(name) : widget.catalog.remove(name));
      if (mounted) setState(() => _editing = _editing == name ? null : _editing);
    } on Object catch (error) {
      if (mounted) setState(() => _problem = error.toString());
    }
  }

  bool get _nameOk => RegExp(r'^[A-Za-z0-9_-]{1,40}$').hasMatch(_newName.text) &&
      !widget.catalog.providers.any((p) => p.name == _newName.text);

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.catalog,
    builder: (context, _) {
      final catalog = widget.catalog;
      final scheme = Theme.of(context).colorScheme;
      if (catalog.problem != null && catalog.providers.isEmpty) {
        return SettingsGroup(title: context.t('voice.host.providers'), children: [
          SettingsRow(
            key: const Key('speech-host-problem'),
            title: context.t('voice.host.providers_unavailable'),
            description: catalog.problem,
            child: true,
          ),
        ]);
      }
      return SettingsGroup(title: context.t('voice.host.providers'), children: [
        for (final provider in catalog.providers) ...[
          SettingsRow(
            key: Key('speech-provider-${provider.name}'),
            title: provider.name,
            description: [
              if (!provider.enabled) context.t('switch.off') else provider.problem ?? (provider.description.isEmpty ? provider.title : provider.description),
              if (provider.layer case final layer?) context.t('voice.host.layer', {'layer': layer}),
            ].join(' · '),
            control: Row(mainAxisSize: MainAxisSize.min, children: [
              if (provider.enabled)
                TextButton(
                  key: Key('speech-edit-${provider.name}'),
                  onPressed: () => setState(() => _editing = _editing == provider.name ? null : provider.name),
                  child: Text(context.t(_editing == provider.name ? 'tasks.close' : 'nav.settings')),
                ),
              if (provider.layer != null)
                OffSwitch(
                  key: Key('speech-switch-${provider.name}'),
                  on: provider.enabled,
                  label: context.t('switch.turn', {'name': provider.name}),
                  onChanged: (on) => _turn(provider.name, on: on),
                )
              else
                IconButton(
                  key: Key('speech-remove-${provider.name}'),
                  tooltip: context.t('voice.host.remove_tip', {'name': provider.name}),
                  icon: const Icon(Icons.delete_outline),
                  onPressed: () => _remove(provider.name),
                ),
            ]),
          ),
          if (_editing == provider.name && provider.enabled)
            if (catalog.types.where((t) => t.id == provider.kind).firstOrNull case final kind?)
              ProviderSettingsForm(key: Key('speech-form-${provider.name}'), catalog: catalog, kind: kind, name: provider.name, provider: provider),
        ],
        SettingsRow(
          key: const Key('speech-add'),
          title: context.t('voice.host.add_title'),
          description: context.t('voice.host.add_help'),
          below: Row(children: [
            DropdownButton<SpeechKind>(
              key: const Key('speech-new-kind'),
              hint: Text(context.t('voice.host.kind')),
              value: _newKind,
              items: [for (final kind in catalog.types) DropdownMenuItem(value: kind, child: Text(kind.title))],
              onChanged: (kind) => setState(() => _newKind = kind),
            ),
            const SizedBox(width: 12),
            Expanded(
              child: TextField(
                key: const Key('speech-new-name'),
                controller: _newName,
                decoration: InputDecoration(isDense: true, hintText: context.t('voice.host.name_hint')),
                onChanged: (_) => setState(() {}),
              ),
            ),
          ]),
        ),
        if (_newKind case final kind? when _nameOk)
          ProviderSettingsForm(key: Key('speech-new-${kind.id}-${_newName.text}'), catalog: catalog, kind: kind, name: _newName.text),
        if (_problem case final problem?)
          Padding(padding: const EdgeInsets.all(8), child: Text(problem, style: TextStyle(color: scheme.error))),
      ]);
    },
  );
}
