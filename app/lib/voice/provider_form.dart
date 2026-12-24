import 'package:material_ui/material_ui.dart';

import '../forms/shared_settings_form.dart';
import '../l10n/app_text.dart';
import 'host_speech.dart';
import 'speech_backend.dart';

/// Draws the settings of one speech provider from the document the host serves for its kind (a schema and a form, drawn by
/// [SharedSettingsForm]). Saving writes the host's canoa.cfg through `speech/configure`.
class ProviderSettingsForm extends StatelessWidget {
  const ProviderSettingsForm({super.key, required this.catalog, required this.kind, required this.name, this.provider, this.saveLabel, this.onSaved});

  final HostSpeechCatalog catalog;
  final SpeechKind kind;

  /// The name the provider is saved under.
  final String name;

  /// The provider as the host lists it, for the values to start from; null for a new one.
  final HostSpeechProvider? provider;

  /// What the save button says, in place of Add for a new provider and Save for a listed one.
  final String? saveLabel;

  /// Called once the host has saved it.
  final VoidCallback? onSaved;

  @override
  Widget build(BuildContext context) => SharedSettingsForm(
    schema: kind.schema,
    form: kind.form,
    name: name,
    values: provider?.settings ?? const {},
    saveLabel: saveLabel ?? context.t(provider == null ? 'collection.add' : 'common.save'),
    onSave: (settings, from) async {
      try {
        await catalog.save(name, kind.id, settings);
        onSaved?.call();
        return null;
      } on SpeechFailure catch (failure) {
        return failure.message;
      }
    },
  );
}
