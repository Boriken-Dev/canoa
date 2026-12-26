import 'dart:convert';

import 'package:caney/shell.dart';
import 'package:material_ui/material_ui.dart';

/// What the person chose for the whole app. An app with many settings may describe them by a schema and draw the page from it.
class Settings extends ChangeNotifier {
  Settings(this._store) {
    try {
      final kept = jsonDecode(_store.readNow() ?? '{}') as Map;
      theme = ThemeMode.values.asNameMap()[kept['theme']] ?? theme;
      names = kept['names'] == true;
      keys = Map.from(kept['keys'] as Map? ?? keys);
    } on Object catch (error) {
      debugPrint('The settings could not be read: $error');
    }
  }

  final SyncLayoutStore _store;
  ThemeMode theme = ThemeMode.system;
  bool names = false;

  /// The person's own keys, by shortcut.
  Map<String, String> keys = const {};

  Future<void> change(VoidCallback set) async {
    set();
    notifyListeners();
    try {
      await _store.write(
        jsonEncode({'theme': theme.name, 'names': names, 'keys': keys}),
      );
    } on Object catch (error) {
      debugPrint('The settings could not be kept: $error');
    }
  }

  /// `Mod` is Cmd on a Mac and Ctrl elsewhere.
  ShortcutTable get shortcuts => ShortcutTable(const [
    ShortcutSpec(id: 'find', what: 'Find a command', keys: 'Mod+K'),
    ShortcutSpec(id: 'rail', what: 'Fold the sections', keys: 'Mod+B'),
    ShortcutSpec(id: 'settings', what: 'Open the settings', keys: 'Mod+,'),
  ], overrides: keys);
}

class SettingsPage extends StatelessWidget {
  const SettingsPage(this.settings, {super.key});

  final Settings settings;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: settings,
    builder: (context, _) => ListView(
      padding: const EdgeInsets.all(24),
      children: [
        SettingsGroup(
          title: 'Look',
          children: [
            SettingsRow(
              title: 'Theme',
              controlSaysTitle: true,
              control: SegmentedChoice(
                label: 'Theme',
                compact: true,
                options: const [
                  SegmentOption(value: ThemeMode.system, label: 'System'),
                  SegmentOption(value: ThemeMode.light, label: 'Light'),
                  SegmentOption(value: ThemeMode.dark, label: 'Dark'),
                ],
                selected: settings.theme,
                onChanged: (to) => settings.change(() => settings.theme = to),
              ),
            ),
            SettingsSwitch(
              title: 'Names in the narrow rail',
              description: 'Each section has its name under its icon.',
              value: settings.names,
              onChanged: (to) => settings.change(() => settings.names = to),
            ),
          ],
        ),
        const SizedBox(height: 24),
        ShortcutSettings(
          title: 'Shortcuts',
          table: settings.shortcuts,
          onChanged: (to) => settings.change(() => settings.keys = to),
        ),
      ],
    ),
  );
}
