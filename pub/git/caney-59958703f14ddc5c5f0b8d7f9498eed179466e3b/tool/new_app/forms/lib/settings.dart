import 'dart:convert';

import 'package:caney/appearance.dart';
import 'package:caney/shell.dart';
import 'package:guatiao_flutter/guatiao_flutter.dart';
import 'package:material_ui/material_ui.dart';

/// What the person may choose of the app's own, as a JSON Schema: a property more here is a setting more on the page,
/// checked and kept. The look, the mode and the language are [Settings.appearance], which caney draws.
const _schema = {
  'type': 'object',
  'properties': {
    'names': {
      'type': 'boolean',
      'title': 'Names in the narrow rail',
      'description': 'Each section has its name under its icon.',
      'default': false,
    },
    'person': {
      'type': 'string',
      'title': 'Your name',
      'description': 'Stands in for a text of the app. Nothing reads it yet.',
      'maxLength': 40,
    },
  },
};

/// What the person chose for the whole app.
class Settings extends ChangeNotifier {
  Settings(this._store) {
    _read(_store.readNow());
    fields.addListener(_changed);
  }

  final SyncLayoutStore _store;

  /// What was read or written last.
  String? _text;

  /// What the page draws. Its words are English: for another language give it a `FormWords` of the app's.
  final fields = FormModel(schema: _schema);

  /// Each setting that passed its check last, by its name in the schema, and the person's own keys.
  Map<String, Object?> _kept = {};

  /// The look, the mode and the language.
  AppearanceChoice get appearance => AppearanceChoice.fromMap(
    _kept['appearance'] as Map<String, Object?>? ?? const {},
  );
  Future<void> keepAppearance(AppearanceChoice to) {
    _kept['appearance'] = to.toMap();
    return _keep();
  }

  bool get names => _kept['names'] == true;

  /// The person's own keys, by shortcut.
  Map<String, String> get keys =>
      _kept['keys'] as Map<String, String>? ?? const {};
  set keys(Map<String, String> to) {
    _kept['keys'] = to;
    _keep();
  }

  void _read(String? text) {
    _text = text;
    try {
      final kept = jsonDecode(text ?? '{}') as Map<String, Object?>;
      kept['keys'] = Map<String, String>.from(kept['keys'] as Map? ?? const {});
      kept['appearance'] = Map<String, Object?>.from(
        kept['appearance'] as Map? ?? const {},
      );
      _kept = kept;
      for (final name in fields.schema.memberKeys) {
        final value = kept[name];
        if (value == null) {
          fields.remove(name);
        } else {
          fields.setValue(name, value);
        }
      }
    } on Object catch (error) {
      debugPrint('The settings could not be read: $error');
    }
  }

  /// Takes what the store has now, where another tab has changed it.
  void take() {
    final text = _store.readNow();
    if (text == _text) return;
    fields.removeListener(_changed);
    _read(text);
    fields.addListener(_changed);
    notifyListeners();
  }

  // One that does not pass stays on the page with what is wrong with it, and what was kept of it stays kept.
  void _changed() {
    final problems = fields.check(), now = fields.value();
    for (final name in fields.schema.memberKeys) {
      if (!problems.containsKey(name)) _kept[name] = now[name];
    }
    _keep();
  }

  Future<void> _keep() async {
    notifyListeners();
    final text = _text = jsonEncode(_kept);
    try {
      await _store.write(text);
    } on Object catch (error) {
      debugPrint('The settings could not be kept: $error');
    }
  }

  @override
  void dispose() {
    fields.dispose();
    super.dispose();
  }

  /// `Mod` is Cmd on a Mac and Ctrl elsewhere.
  ShortcutTable get shortcuts => ShortcutTable(const [
    ShortcutSpec(id: 'find', what: 'Find a command', keys: 'Mod+K'),
    ShortcutSpec(id: 'rail', what: 'Fold the sections', keys: 'Mod+B'),
    ShortcutSpec(id: 'settings', what: 'Open the settings', keys: 'Mod+,'),
  ], overrides: keys);
}

class SettingsPage extends StatelessWidget {
  const SettingsPage(this.settings, this.appearance, {super.key});

  final Settings settings;
  final Appearance appearance;

  @override
  Widget build(BuildContext context) => ListView(
    padding: const EdgeInsets.all(24),
    children: [
      AppearanceSettings(appearance: appearance),
      const SizedBox(height: 24),
      SettingsGroup(
        title: 'General',
        children: [
          IntakeFormView(
            model: settings.fields,
            fieldBuilder: _field,
            frame: _row,
          ),
        ],
      ),
      const SizedBox(height: 24),
      ListenableBuilder(
        listenable: settings,
        builder: (context, _) => ShortcutSettings(
          title: 'Shortcuts',
          table: settings.shortcuts,
          onChanged: (to) => settings.keys = to,
        ),
      ),
    ],
  );

  /// A choice and a switch are caney's; the form's own control stands for every other kind.
  static Widget _field(
    BuildContext context,
    FormFieldSlot slot,
    Widget standard,
  ) {
    final schema = slot.schema;
    final value = slot.isHeld ? slot.value : schema.defaultValue;
    if (schema.isBool) {
      return SettingsSwitch(
        title: slot.title,
        description: _help(slot),
        value: value == true,
        onChanged: slot.setValue,
      );
    }
    if (schema.choices case final choices?) {
      return _row(
        context,
        slot,
        SegmentedChoice(
          label: slot.title,
          compact: true,
          options: [
            for (final each in choices)
              SegmentOption(value: each, label: schema.labelOf(each)),
          ],
          selected: value,
          onChanged: slot.setValue,
        ),
      );
    }
    return standard;
  }

  static String? _help(FormFieldSlot slot) =>
      slot.help.isEmpty ? null : slot.help;

  static Widget _row(
    BuildContext context,
    FormFieldSlot slot,
    Widget control,
  ) => SettingsRow(
    title: slot.title,
    description: _help(slot),
    content: switch (slot.problem) {
      final problem? => Text(
        problem,
        style: TextStyle(color: Theme.of(context).colorScheme.error),
      ),
      null => null,
    },
    controlSaysTitle: true,
    control: control,
  );
}
