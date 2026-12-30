/// One provider's settings as a form with a save button: a [SharedForm] over a schema and its form, the values the host holds, and what
/// [SharedSettingsForm.onSave] is given when it is pressed.
library;

import 'package:material_ui/material_ui.dart';

import '../l10n/app_text.dart';
import 'shared_form.dart';

/// [onSave] is given what was set (a secret left as it was is [secretPlaceholder], one taken out is absent) and where each member marked
/// `x-from-secret` comes from, and answers why it could not save, or null. Keys are `<keyPrefix>-save` and `<keyPrefix>-save-error`, so
/// a screen with two forms names them apart; the members' are the form's own.
class SharedSettingsForm extends StatefulWidget {
  const SharedSettingsForm({
    super.key,
    required this.schema,
    required this.form,
    required this.name,
    required this.onSave,
    this.values = const {},
    this.sources = const {},
    this.choices = const [],
    this.saveLabel,
    this.keyPrefix = 'speech',
    this.controller,
  });

  final Map<String, Object?> schema, form;

  /// The name the provider is saved under; it starts the name a secret is given by default.
  final String name;

  /// What each setting is now.
  final Map<String, Object?> values;

  /// Where each setting marked `x-from-secret` comes from now.
  final Map<String, SecretSource> sources;

  /// The entries that may give such a setting.
  final List<SecretSourceChoice> choices;
  final String? saveLabel;
  final String keyPrefix;

  /// What the form holds, for a caller that fills a member in itself; it is the caller's to dispose. Null to have one of its own.
  final SharedFormController? controller;
  final Future<String?> Function(Map<String, Object?> settings, Map<String, SecretSource> from) onSave;

  @override
  State<SharedSettingsForm> createState() => _SharedSettingsFormState();
}

class _SharedSettingsFormState extends State<SharedSettingsForm> {
  final _own = SharedFormController();
  SharedFormController get _form => widget.controller ?? _own;
  String? _problem;
  bool _saving = false;

  @override
  void dispose() {
    _own.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    if (!_form.check()) {
      setState(() => _problem = AppText.of(context)('form.fix'));
      return;
    }
    final settings = _form.values();
    final from = <String, SecretSource>{
      for (final MapEntry(:key, :value) in _form.sources.entries)
        if (value != null && value.entry.isNotEmpty && value.name.isNotEmpty && _form.isShown(key)) key: value,
    };
    setState(() {
      _saving = true;
      _problem = null;
    });
    try {
      final problem = await widget.onSave(settings, from);
      if (mounted) setState(() => _problem = problem);
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final prefix = widget.keyPrefix;
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      SharedForm(
        controller: _form,
        schema: widget.schema,
        form: widget.form,
        values: widget.values,
        sources: widget.sources,
        sourceChoices: widget.choices,
        sourceNamePrefix: widget.name,
      ),
      if (_problem case final problem?)
        Padding(
          padding: const EdgeInsets.all(8),
          child: Text(problem, key: Key('$prefix-save-error'), style: TextStyle(color: Theme.of(context).colorScheme.error)),
        ),
      Align(
        alignment: Alignment.centerRight,
        child: Padding(
          padding: const EdgeInsets.all(8),
          child: FilledButton(key: Key('$prefix-save'), onPressed: _saving ? null : _save, child: Text(widget.saveLabel ?? AppText.of(context)('common.save'))),
        ),
      ),
    ]);
  }
}
