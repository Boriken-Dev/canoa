import 'dart:async';
import 'dart:convert';

import 'package:caney/appearance.dart';
import 'package:caney/shell.dart';
import 'package:caney_forms/caney_forms.dart';
import 'package:material_ui/material_ui.dart';

/// Which general settings the editor draws.
const _fields = {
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
};
const _schema = {'type': 'object', 'properties': _fields};

/// What the person chose for the whole app.
class Settings extends ChangeNotifier {
  Settings(this._store) {
    _read(_store.readNow());
  }

  final SyncLayoutStore _store;

  /// What was read or written last.
  String? _text;

  /// The write now on its way.
  Future<void> _writing = Future.value();

  /// The look, the mode and the language.
  AppearanceChoice appearance = const AppearanceChoice();

  /// The person's own keys, by shortcut.
  Map<String, String> keys = const {};

  /// What the form keeps, by field.
  Map<String, Object?> _general = const {};

  bool get names => _general['names'] == true;

  FormModel draft() => FormModel(
    schema: _schema,
    value: {for (final name in _fields.keys) name: ?_general[name]},
  );

  /// The form's save: what it shows is kept only once it is written, so a store
  /// that refuses is said by the form.
  Future<Map<String, String>> saveForm(FormModel draft) async {
    final values = draft.value();
    final general = {
      for (final name in draft.schema.memberKeys) name: values[name],
    };
    await _next(() async {
      await _write(general);
      _general = general;
    });
    notifyListeners();
    return const {};
  }

  /// One write at a time, each made of what is newest when its turn comes, so
  /// that a slow one puts no old values over new ones.
  Future<void> _next(Future<void> Function() write) {
    final done = _writing.then((_) => write());
    _writing = done.catchError((Object _) {});
    return done;
  }

  void _read(String? text) {
    _text = text;
    try {
      final kept = jsonDecode(text ?? '{}') as Map;
      appearance = AppearanceChoice.fromMap(
        Map.from(kept['appearance'] as Map? ?? const {}),
      );
      keys = Map.from(kept['keys'] as Map? ?? const {});
      _general = {
        for (final name in _fields.keys)
          if (kept.containsKey(name)) name: kept[name],
      };
    } on Object catch (error) {
      debugPrint('The settings could not be read: ${error.runtimeType}');
    }
  }

  Future<void> keepAppearance(AppearanceChoice to) =>
      change(() => appearance = to);

  /// Takes what the store has now, where another tab has changed it.
  void take() {
    final text = _store.readNow();
    if (text == _text) return;
    _read(text);
    notifyListeners();
  }

  /// In force at once, and written after.
  Future<void> change(VoidCallback set) async {
    set();
    notifyListeners();
    try {
      await _next(() => _write(_general));
    } on Object catch (error) {
      debugPrint('The settings could not be kept: ${error.runtimeType}');
    }
  }

  Future<void> _write(Map<String, Object?> general) {
    final text = jsonEncode({
      ...general,
      'appearance': appearance.toMap(),
      'keys': keys,
    });
    return _store.write(text).then((_) => _text = text);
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

  Future<void> _edit(BuildContext context) async {
    final draft = settings.draft();
    try {
      await showCaneyFormDialog(
        context,
        title: 'General settings',
        builder: (_) => CaneyForm(model: draft, onSave: settings.saveForm),
      );
    } finally {
      draft.dispose();
    }
  }

  @override
  Widget build(BuildContext context) => ListView(
    padding: const EdgeInsets.all(24),
    children: [
      AppearanceSettings(appearance: appearance),
      const SizedBox(height: 24),
      SettingsGroup(
        children: [
          SettingsRow(
            title: 'General settings',
            onTap: () => unawaited(_edit(context)),
          ),
        ],
      ),
      const SizedBox(height: 24),
      ListenableBuilder(
        listenable: settings,
        builder: (context, _) => ShortcutSettings(
          title: 'Shortcuts',
          table: settings.shortcuts,
          onChanged: (to) => settings.change(() => settings.keys = to),
        ),
      ),
    ],
  );
}
