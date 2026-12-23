import 'package:caney/shell.dart' show ShortcutSpec, ShortcutTable;
import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

import '../selectable.dart';

bool get _onMac => defaultTargetPlatform == TargetPlatform.macOS;

/// Every shortcut the app has, in the order the help sheet and Settings › Shortcuts list them. On a Mac the assistant is
/// Control+Command+I, since Option+I types a character there.
List<ShortcutSpec> get appShortcuts => [
  const ShortcutSpec(id: 'palette', what: 'Open the command palette', keys: 'Mod+K'),
  ShortcutSpec(id: 'assistant', what: 'Open the assistant, or hide it', keys: _onMac ? 'Ctrl+⌘+I' : 'Ctrl+Alt+I'),
  const ShortcutSpec(id: 'find', what: 'Find in the conversation', keys: 'Mod+F'),
  const ShortcutSpec(id: 'new_session', what: 'Start a new session', keys: 'Mod+N'),
  const ShortcutSpec(id: 'close_session', what: 'Close the active conversation', keys: 'Mod+W'),
  const ShortcutSpec(id: 'toggle_index', what: 'Hide or show the section index', keys: 'Mod+B'),
  const ShortcutSpec(id: 'toggle_right', what: 'Hide or show the right panel', keys: 'Mod+Alt+B'),
  const ShortcutSpec(id: 'toggle_bottom', what: 'Hide or show the bottom panel', keys: 'Mod+`'),
  const ShortcutSpec(id: 'settings', what: 'Open Settings', keys: 'Mod+,'),
  const ShortcutSpec(id: 'zoom_in', what: 'Make the interface larger', keys: 'Mod+='),
  const ShortcutSpec(id: 'zoom_out', what: 'Make the interface smaller', keys: 'Mod+-'),
  const ShortcutSpec(id: 'zoom_reset', what: 'Draw the interface at its own size', keys: 'Mod+0'),
  const ShortcutSpec(id: 'dictation', what: 'Dictate into the message, and stop', keys: 'Mod+Shift+Space'),
  const ShortcutSpec.note(id: 'paste_file', what: 'Paste: an image or files go with it, long text as a file', shown: 'Mod+V in a message'),
  const ShortcutSpec.note(id: 'select_all', what: 'Select all of the conversation, or of the message being written', shown: 'Mod+A'),
  const ShortcutSpec.note(id: 'copy', what: 'Copy what is selected', shown: 'Mod+C'),
  const ShortcutSpec.note(id: 'session_digit', what: 'Go to that session in the list', shown: 'Mod+1 … Mod+9'),
  const ShortcutSpec.note(id: 'next_session', what: 'Go to the next or previous session', shown: 'Mod+Tab, Mod+Shift+Tab'),
  const ShortcutSpec(id: 'focus_composer', what: 'Write a message', keys: 'Mod+L'),
  const ShortcutSpec.note(id: 'recall_prompt', what: 'Bring back the last message sent here', shown: '↑ in an empty message'),
  const ShortcutSpec(id: 'stop_turn', what: 'Stop the turn', keys: 'Mod+.'),
  const ShortcutSpec(id: 'stop_turn_esc', what: 'Stop the working turn', keys: 'Esc'),
  const ShortcutSpec(id: 'allow_once', what: 'Allow once what the agent asks', keys: 'Mod+Shift+A'),
  const ShortcutSpec(id: 'reject_once', what: 'Refuse once what the agent asks', keys: 'Mod+Shift+R'),
  const ShortcutSpec(id: 'show_changes', what: 'Show the changes', keys: 'Mod+Shift+D'),
  const ShortcutSpec(id: 'shortcut_help', what: 'Show these shortcuts', keys: 'Mod+/'),
];

/// The shortcut table with the person's `[shortcuts]` from canoa.cfg over the defaults: what the window binds, and what the help
/// sheet and Settings show. Built for the platform of the moment, so a test that changes it reads its keys.
ShortcutTable shortcutTable([Map<String, String> overrides = const {}]) => ShortcutTable(appShortcuts, overrides: overrides);

/// The keys that start and end a dictation, as the tooltip and the help sheet name them.
String get dictationKeys => shortcutTable().keys('dictation')!;

/// The keys that open the assistant, as the tooltip names them.
String get assistantKeys => shortcutTable().keys('assistant')!;

/// The keyboard shortcuts, for the person to read.
Future<void> showShortcutHelp(BuildContext context, {Map<String, String> overrides = const {}}) => showSelectableDialog<void>(
  context: context,
  builder: (context) => AlertDialog(
    title: const Text('Keyboard shortcuts'),
    content: SizedBox(
      width: 460,
      child: SingleChildScrollView(
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          for (final line in shortcutTable(overrides).help)
            ListTile(
              dense: true,
              title: Text(line.what),
              trailing: Text(line.keys, style: const TextStyle(fontWeight: FontWeight.w600)),
            ),
        ]),
      ),
    ),
    actions: [TextButton(onPressed: () => Navigator.pop(context), child: const Text('Close'))],
  ),
);
