import 'dart:async' show unawaited;

import 'package:caney/caney.dart' show AppWindows, LanguageNames, ShortcutSpec, ShortcutTable, WebWindowFallback;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' show ChatDensity, ChatLook;
import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:material_ui/material_ui.dart';

import '../brand.dart';
import '../l10n/app_text.dart';
import '../chat/palette.dart' show shortcutTable;
import '../config/canoa_config.dart';
import '../ledger/session_ledger.dart';
import '../popout/open_in.dart';
import '../theme/interface_zoom.dart' show zoomSteps;
import '../theme/look.dart';
import '../theme/vendor_looks.dart';
import '../workspace/workspace_template.dart';
import 'settings_controller.dart';
import 'settings_row.dart';

/// Tray and window, and what the session list keeps.
class GeneralSection extends StatefulWidget {
  const GeneralSection({super.key, required this.controller, this.hostWorkspacePreview});

  final SettingsController controller;

  /// What the host would make of a template; null where there is no host to ask.
  final Future<String?> Function(String template)? hostWorkspacePreview;

  @override
  State<GeneralSection> createState() => _GeneralSectionState();
}

class _GeneralSectionState extends State<GeneralSection> {
  late final _workspace = TextEditingController(text: widget.controller.config.sessions.workspace);
  String? _workspaceProblem;
  String? _hostAskedFor;
  Future<String?>? _hostAsked;

  /// What the host makes of [template], asked once for each text the field holds; null where there is no host to ask.
  Future<String?>? _hostPreviewOf(String template) {
    final ask = widget.hostWorkspacePreview;
    if (ask == null) return null;
    if (_hostAskedFor != template) {
      _hostAskedFor = template;
      _hostAsked = ask(template);
    }
    return _hostAsked;
  }

  @override
  void dispose() {
    _workspace.dispose();
    super.dispose();
  }

  LedgerSettings _sessions(
    CanoaConfig config, {
    int? keep,
    String? workspace,
    WhileWorking? whileWorking,
    QueueDelivery? queueDelivery,
  }) => LedgerSettings(
    keep: keep ?? config.sessions.keep,
    workspace: workspace ?? config.sessions.workspace,
    harnesses: config.sessions.harnesses,
    whileWorking: whileWorking ?? config.sessions.whileWorking,
    queueDelivery: queueDelivery ?? config.sessions.queueDelivery,
  );

  void _setWorkspace(String template, {bool text = false}) {
    if (text) _workspace.text = template;
    setState(() => _workspaceProblem = workspaceProblem(template));
    if (_workspaceProblem == null) widget.controller.change((c) => c.copyWith(sessions: _sessions(c, workspace: template)));
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.controller,
    builder: (context, _) {
      final c = widget.controller;
      final config = c.config;
      final problem = _workspaceProblem;
      return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        if (!kIsWeb)
          SettingsGroup(title: 'Window', children: [
            SwitchRow(
              key: const Key('settings-start-at-login'),
              title: 'Start ${Brand.name} when I sign in',
              configKey: const ['desktop', 'start_at_login'],
              description: '${Brand.name} starts hidden in the tray when you sign in to this computer, for you only',
              machine: true,
              value: config.startAtLogin ?? false,
              onChanged: (v) => c.change((x) => x.copyWith(startAtLogin: v)),
            ),
            SwitchRow(
              title: 'Start hidden in the tray',
              configKey: const ['desktop', 'start_hidden'],
              description: '${Brand.name} starts with no window; open it from the tray icon',
              machine: true,
              value: config.startHidden,
              onChanged: (v) => c.change((x) => x.copyWith(startHidden: v)),
            ),
            SwitchRow(
              title: 'Close the window to the tray',
              configKey: const ['desktop', 'close_to_tray'],
              description: 'Closing keeps ${Brand.name} and its sessions running',
              machine: true,
              value: config.closeToTray,
              onChanged: (v) => c.change((x) => x.copyWith(closeToTray: v)),
            ),
            SwitchRow(
              title: 'Minimize the window to the tray',
              configKey: const ['desktop', 'minimize_to_tray'],
              description: 'Minimizing hides the window instead of leaving it on the taskbar',
              machine: true,
              value: config.minimizeToTray,
              onChanged: (v) => c.change((x) => x.copyWith(minimizeToTray: v)),
            ),
          ]),
        SettingsGroup(title: 'Sessions', children: [
          ChoiceRow<int>(
            title: 'Sessions remembered',
            configKey: const ['sessions', 'keep'],
            description: 'The least recently used go first',
            fieldKey: const Key('settings-keep'),
            value: config.sessions.keep,
            choices: [for (final n in {0, 50, 200, 1000, config.sessions.keep}.toList()..sort()) (n, n == 0 ? 'None' : '$n')],
            onChanged: (v) => c.change((x) => x.copyWith(sessions: _sessions(x, keep: v))),
          ),
          ChoiceRow<WhileWorking>(
            title: 'Enter while the agent works',
            configKey: const ['sessions', 'while_working'],
            description: 'Queue sends it when the turn ends; Steer gives it to the agent now, stopping the turn of an agent that takes nothing while it works. Alt+Enter does the other',
            fieldKey: const Key('settings-while-working'),
            value: config.sessions.whileWorking,
            choices: const [(WhileWorking.queue, 'Queue it'), (WhileWorking.steer, 'Steer the turn')],
            onChanged: (v) => c.change((x) => x.copyWith(sessions: _sessions(x, whileWorking: v))),
          ),
          ChoiceRow<QueueDelivery>(
            title: 'Queued messages go',
            configKey: const ['sessions', 'queue_delivery'],
            description: 'Together sends everything queued as one message when the turn ends; one at a time sends one with each turn',
            fieldKey: const Key('settings-queue-delivery'),
            value: config.sessions.queueDelivery,
            choices: const [(QueueDelivery.merge, 'Together'), (QueueDelivery.each, 'One at a time')],
            onChanged: (v) => c.change((x) => x.copyWith(sessions: _sessions(x, queueDelivery: v))),
          ),
          if (widget.hostWorkspacePreview != null)
            FutureBuilder<String?>(
              future: problem == null ? _hostPreviewOf(_workspace.text) : null,
              builder: (context, shown) => SettingsRow(
              title: 'Where chats keep their files',
              configKey: const ['sessions', 'workspace'],
              onLayerReset: () {
                widget.controller.change((c) => c.resetKey(const ['sessions', 'workspace']));
                _setWorkspace(widget.controller.config.sessions.workspace, text: true);
              },
              description: (shown.connectionState == ConnectionState.done ? shown.data : null) == null
                  ? 'A template; the workspace it makes is shown under the field'
                  : 'Now: ${(shown.connectionState == ConnectionState.done ? shown.data : null)}',
              machine: true,
              below: TextField(
                key: const Key('settings-workspace'),
                controller: _workspace,
                decoration: InputDecoration(
                  isDense: true,
                  errorText: problem,
                  errorMaxLines: 3,
                  border: const OutlineInputBorder(),
                  suffixIcon: _workspace.text == defaultWorkspace
                      ? null
                      : IconButton(
                          key: const Key('settings-workspace-reset'),
                          tooltip: 'Use the default',
                          icon: const Icon(Icons.restart_alt),
                          onPressed: () => _setWorkspace(defaultWorkspace, text: true),
                        ),
                ),
                onChanged: _setWorkspace,
              ),
            ),
            ),
        ]),
      ]);
    },
  );
}

/// The families a person can choose, each by id and name: the built-in ones, those the host lists, and the one the config names
/// when the host lists no such family, so a choice made elsewhere is kept and shown rather than lost.
List<(String, String)> _families(String chosen) => [
  for (final id in {canoaLookId, terminalLookId, ...vendorLooks.families, chosen}) (id, vendorLooks.labelOf(id)),
];

/// Look, mode and the detail of the agent's work, with a preview of the choice.
class AppearanceSection extends StatelessWidget {
  const AppearanceSection({super.key, required this.controller});

  final SettingsController controller;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([controller, vendorLooks]),
    builder: (context, _) {
      final config = controller.config;
      final fallback = vendorLooks.fallbackReason(config.look);
      return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        SettingsGroup(title: 'Theme', children: [
          ChoiceRow<String>(
            title: 'Family',
            configKey: const ['appearance', 'look'],
            description: '${Brand.name}\'s own, a terminal\'s lines, or a look an agent this host runs brings; the mode is set apart',
            fieldKey: const Key('settings-look'),
            value: config.look,
            choices: _families(config.look),
            onChanged: (v) => controller.change((c) => c.copyWith(look: v)),
          ),
          if (fallback != null)
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 0, 16, 8),
              child: Text(fallback, key: const Key('settings-look-fallback'), style: Theme.of(context).textTheme.bodySmall),
            ),
          SwitchRow(
            title: 'Follow the selected agent',
            configKey: const ['appearance', 'follow_provider'],
            description: 'A conversation with an agent that brings a look draws in it; any other agent, and every page but the conversations, use the family above',
            value: config.followProvider,
            onChanged: (v) => controller.change((c) => c.copyWith(followProvider: v)),
          ),
          ChoiceRow<String>(
            title: 'Mode',
            configKey: const ['appearance', 'mode'],
            description: 'Follow the system, or stay dark or light',
            fieldKey: const Key('settings-mode'),
            value: config.mode.isEmpty ? 'dark' : config.mode,
            choices: const [('dark', 'Dark'), ('light', 'Light'), ('system', 'Follow the system')],
            onChanged: (v) => controller.change((c) => c.copyWith(mode: v)),
          ),
          ChoiceRow<String>(
            title: context.t('settings.language'),
            configKey: const ['appearance', 'language'],
            description: context.t('settings.language_description'),
            fieldKey: const Key('settings-language'),
            value: AppText.of(context).languages.contains(config.language) ? config.language : '',
            choices: [
              ('', context.t('settings.language_system')),
              for (final code in AppText.of(context).languages) (code, AppText.of(context).ownNameOfLanguage(code)),
            ],
            onChanged: (v) => controller.change((c) => c.copyWith(language: v)),
          ),
          ChoiceRow<double>(
            title: context.t('settings.zoom'),
            configKey: const ['appearance', 'zoom'],
            description: context.t('settings.zoom_description'),
            fieldKey: const Key('settings-zoom'),
            value: config.zoom,
            choices: [
              for (final step in {...zoomSteps, config.zoom}.toList()..sort()) (step, '${(step * 100).round()}%'),
            ],
            onChanged: (v) => controller.change((c) => c.copyWith(zoom: v)),
          ),
          ChoiceRow<ChatDensity>(
            title: 'Detail of the agent\'s work',
            configKey: const ['appearance', 'density'],
            description: 'Normal folds a finished turn into one line; Verbose shows every step',
            fieldKey: const Key('settings-density'),
            value: config.density,
            choices: [for (final density in ChatDensity.values) (density, density.label)],
            onChanged: (v) => controller.change((c) => c.copyWith(density: v)),
          ),
          ChoiceRow<OpenIn>(
            title: context.t('settings.open_in'),
            configKey: const ['appearance', 'open_in'],
            description: switch (AppWindows.maybeOf(context)) {
              final windows? when !windows.available => context.t(switch (windows.webFallback) {
                WebWindowFallback.engine => 'settings.open_in_unavailable_engine',
                WebWindowFallback.frame => 'settings.open_in_unavailable_frame',
                WebWindowFallback.start => 'settings.open_in_unavailable_start',
                WebWindowFallback.windowing => 'settings.open_in_unavailable_windowing',
                WebWindowFallback.app => 'settings.open_in_unavailable_app',
                null => 'settings.open_in_unavailable',
              }),
              _ => context.t('settings.open_in_description'),
            },
            fieldKey: const Key('settings-open-in'),
            value: config.openIn,
            choices: [(OpenIn.thisWindow, context.t('settings.open_in_this')), (OpenIn.newWindows, context.t('settings.open_in_new'))],
            onChanged: (v) => controller.change((c) => c.copyWith(openIn: v)),
          ),
        ]),
        SettingsGroup(title: context.t('settings.viewers'), children: [
          if (config.viewers.isEmpty)
            SettingsRow(title: context.t('settings.viewers_none'), description: context.t('settings.viewers_description'))
          else
            for (final MapEntry(key: type, value: viewer) in config.viewers.entries)
              SettingsRow(
                title: type,
                description: viewer,
                control: TextButton(
                  key: Key('settings-viewer-reset-$type'),
                  onPressed: () => controller.change((c) => c.copyWith(viewers: {...c.viewers}..remove(type))),
                  child: Text(context.t('settings.viewers_reset')),
                ),
              ),
        ]),
        Padding(
          padding: const EdgeInsets.fromLTRB(4, 0, 4, 8),
          child: Text('Preview', style: Theme.of(context).textTheme.titleSmall),
        ),
        AppearancePreview(look: config.look, mode: config.mode, density: config.density),
      ]);
    },
  );
}

/// A short conversation with a diff, drawn in the look and mode chosen, whichever the app shows now.
class AppearancePreview extends StatelessWidget {
  const AppearancePreview({super.key, required this.look, required this.mode, required this.density});

  final String look;

  /// `[appearance] mode`, empty when none is chosen, which is drawn dark.
  final String mode;
  final ChatDensity density;

  @override
  Widget build(BuildContext context) {
    final bright = switch (mode) {
      'light' => Brightness.light,
      'system' => MediaQuery.platformBrightnessOf(context),
      _ => Brightness.dark,
    };
    final theme = lookNamed(look, density: density).theme(bright);
    final chat = theme.extension<ChatLook>()!;
    final tokens = theme.extension<LookTokens>()!;
    final shell = theme.extension<ShellLook>()!;
    final mono = TextStyle(fontFamily: chat.codeFont, fontSize: 13, color: chat.text);
    Widget line(String sign, String text, Color? background) => Container(
      color: background,
      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 1),
      child: Text('$sign $text', style: mono),
    );
    return Theme(
      data: theme,
      child: Container(
        key: const Key('appearance-preview'),
        padding: const EdgeInsets.all(16),
        decoration: BoxDecoration(color: chat.bg, borderRadius: BorderRadius.circular(12), border: Border.all(color: chat.border)),
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          Align(
            alignment: Alignment.centerRight,
            child: Container(
              padding: EdgeInsets.all(chat.padding),
              decoration: BoxDecoration(color: chat.user, borderRadius: BorderRadius.circular(chat.radius)),
              child: Text('Make the sum test pass', style: TextStyle(color: chat.text, fontSize: chat.bodySize)),
            ),
          ),
          SizedBox(height: chat.gap / 2),
          Text('The sum was subtracting. I changed it to add:', style: TextStyle(color: chat.text, fontSize: chat.bodySize)),
          const SizedBox(height: 8),
          ClipRRect(
            borderRadius: BorderRadius.circular(chat.radius / 2),
            child: Container(
              color: chat.code,
              padding: const EdgeInsets.symmetric(vertical: 6),
              child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                line('-', 'return a - b;', chat.removed),
                line('+', 'return a + b;', chat.added),
              ]),
            ),
          ),
          const SizedBox(height: 8),
          Text('2 tests passed', style: TextStyle(color: chat.muted, fontSize: 13)),
          const SizedBox(height: 12),
          // The shell's navigation, a Store card with its button, and the composer, in the same tokens.
          Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Container(
              width: 96,
              padding: const EdgeInsets.all(8),
              decoration: BoxDecoration(color: shell.rail, borderRadius: BorderRadius.circular(tokens.controlRadius)),
              child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                Container(
                  padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 4),
                  decoration: BoxDecoration(color: shell.selected, borderRadius: BorderRadius.circular(tokens.controlRadius)),
                  child: Text('Fix the sum', maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: tokens.text, fontSize: 12)),
                ),
                Padding(
                  padding: const EdgeInsets.fromLTRB(6, 4, 6, 0),
                  child: Text('Notes', maxLines: 1, style: TextStyle(color: tokens.muted, fontSize: 12)),
                ),
              ]),
            ),
            const SizedBox(width: 8),
            Expanded(
              child: Container(
                padding: const EdgeInsets.all(10),
                decoration: BoxDecoration(color: tokens.surface, borderRadius: BorderRadius.circular(tokens.radius), border: Border.all(color: tokens.border)),
                child: Row(children: [
                  Expanded(child: Text('A Store card', style: TextStyle(color: tokens.text, fontSize: 13))),
                  FilledButton(onPressed: () {}, child: const Text('Add')),
                ]),
              ),
            ),
          ]),
          const SizedBox(height: 8),
          Container(
            padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
            decoration: BoxDecoration(color: chat.composer, borderRadius: BorderRadius.circular(tokens.controlRadius), border: Border.all(color: chat.border)),
            child: Text('Message the agent', style: TextStyle(color: chat.muted, fontSize: chat.bodySize - 2)),
          ),
        ]),
      ),
    );
  }
}

/// The keyboard shortcuts, read from the single shortcut table with any `[shortcuts]` overrides in canoa.cfg, and each override the
/// table did not take with the reason.
class ShortcutsSection extends StatelessWidget {
  const ShortcutsSection({super.key, this.controller});

  final SettingsController? controller;

  static final Listenable _nothing = Listenable.merge(const []);

  Future<void> _editShortcut(BuildContext context, ShortcutSpec spec, String current) async {
    final editController = controller;
    if (editController == null) return;
    final nextValue = await showDialog<String?>(
      context: context,
      builder: (_) => _ShortcutEditDialog(
        spec: spec,
        initial: current,
        hasOverride: editController.config.shortcuts.containsKey(spec.id),
      ),
    );
    if (nextValue == null) return;
    final updated = Map<String, String>.from(editController.config.shortcuts);
    if (nextValue.isEmpty || nextValue == shortcutTable().keys(spec.id)) {
      updated.remove(spec.id);
    } else {
      updated[spec.id] = nextValue;
    }
    await editController.change((config) => config.copyWith(shortcuts: updated));
  }

  /// Why the table did not take [id]'s override [written].
  static String _refusal(BuildContext context, ShortcutTable table, String id, String written) {
    final spec = table.specs.where((spec) => spec.id == id).firstOrNull;
    if (spec == null) return context.t('shortcuts.refused.unknown', {'id': id});
    if (spec.keys == null) return context.t('shortcuts.refused.fixed', {'what': spec.what, 'keys': table.keys(id)});
    return context.t('shortcuts.refused.chord', {'keys': written.trim(), 'what': spec.what, 'default': table.keys(id)});
  }

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: controller ?? _nothing,
      builder: (context, _) {
        final overrides = controller?.config.shortcuts ?? const <String, String>{};
        final table = shortcutTable(overrides);
        return SettingsGroup(children: [
          for (final spec in table.specs)
            SettingsRow(
              title: spec.what,
              control: Row(mainAxisSize: MainAxisSize.min, children: [
                Text(table.keys(spec.id)!, style: const TextStyle(fontWeight: FontWeight.w600)),
                if (spec.keys != null && controller != null) ...[
                  const SizedBox(width: 8),
                  TextButton(
                    key: Key('shortcut-edit-${spec.id}'),
                    onPressed: () => unawaited(_editShortcut(context, spec, table.keys(spec.id)!)),
                    child: const Text('Edit'),
                  ),
                ],
              ]),
            ),
          for (final id in table.rejected)
            SettingsRow(
              key: Key('shortcut-refused-$id'),
              title: context.t('shortcuts.refused', {'id': id}),
              description: _refusal(context, table, id, overrides[id] ?? ''),
            ),
          if (overrides.isNotEmpty && controller != null)
            SettingsRow(
              title: 'Reset shortcut overrides',
              description: 'Restore the built-in keys above.',
              control: TextButton(
                key: const Key('shortcuts-reset'),
                onPressed: () => unawaited(controller!.change((config) => config.copyWith(shortcuts: const {}))),
                child: const Text('Reset'),
              ),
            ),
        ]);
      },
    );
  }
}

class _ShortcutEditDialog extends StatefulWidget {
  const _ShortcutEditDialog({required this.spec, required this.initial, required this.hasOverride});

  final ShortcutSpec spec;
  final String initial;
  final bool hasOverride;

  @override
  State<_ShortcutEditDialog> createState() => _ShortcutEditDialogState();
}

class _ShortcutEditDialogState extends State<_ShortcutEditDialog> {
  late final TextEditingController _controller = TextEditingController(text: widget.initial);
  String? _error;

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  void _submit() {
    final trimmed = _controller.text.trim();
    if (trimmed.isNotEmpty && ShortcutTable.parse(trimmed) == null) {
      setState(() => _error = 'Use a chord such as Ctrl+Shift+K or Esc.');
      return;
    }
    Navigator.pop(context, trimmed);
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: Text(widget.spec.what),
    content: TextField(
      key: Key('shortcut-input-${widget.spec.id}'),
      controller: _controller,
      autofocus: true,
      decoration: InputDecoration(
        labelText: 'Key chord',
        hintText: shortcutTable().keys(widget.spec.id),
        errorText: _error,
      ),
      onSubmitted: (_) => _submit(),
    ),
    actions: [
      if (widget.hasOverride) TextButton(onPressed: () => Navigator.pop(context, ''), child: const Text('Default')),
      TextButton(onPressed: () => Navigator.pop(context), child: const Text('Cancel')),
      TextButton(key: Key('shortcut-save-${widget.spec.id}'), onPressed: _submit, child: const Text('Save')),
    ],
  );
}
