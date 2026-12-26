import 'dart:async';

import 'package:caney/shell.dart' show NoticeKind, ShellDialog, ShellNotices;
import 'package:flutter/foundation.dart' show kIsWeb, visibleForTesting;
import 'package:material_ui/material_ui.dart';

import '../attention/notifications_host.dart';
import '../brand.dart';
import '../desktop/control_client.dart' show ControlFailed, hostWords;
import '../forms/form_dialog.dart';
import '../forms/shared_form.dart';
import '../l10n/app_text.dart';
import '../shell/confirm_remove.dart';
import 'settings_row.dart';

/// Whether the person allowed notices on this device, and why not in a sentence of the platform's when it says one.
typedef NoticeLeave = ({bool allowed, String? why});

/// Settings › Notifications: where each kind of news from the host goes, and the notifiers that can be told. The host decides which
/// events happen and builds what a notice says; this only chooses among what it lists, and writes the choice through it.
class NotificationsSection extends StatefulWidget {
  const NotificationsSection({super.key, this.controller, this.onAllowNotifications, @visibleForTesting this.browser = kIsWeb});

  /// What the host says of its events and notifiers; null for a page with no host.
  final NotificationsController? controller;

  /// Asks the person for leave to notify, where a browser or macOS must ask: never at the start, only when they turn notices on
  /// here (the Allow button, or the desktop's notices for an event).
  final Future<NoticeLeave> Function()? onAllowNotifications;

  /// Whether the device is a browser, which the words of the Allow row name; else it is this computer (macOS).
  final bool browser;

  @override
  State<NotificationsSection> createState() => _NotificationsSectionState();
}

class _NotificationsSectionState extends State<NotificationsSection> {
  NotificationsController? get _host => widget.controller;

  @override
  void initState() {
    super.initState();
    unawaited(_host?.refresh());
  }

  @override
  void didUpdateWidget(NotificationsSection oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.controller != widget.controller) unawaited(_host?.refresh());
  }

  void _say(String message, {NoticeKind kind = NoticeKind.error}) => ShellNotices.maybeOf(context)?.show(message, kind: kind);

  /// Asks for leave to notify in the person's click, and says a refusal in words; [quiet] says nothing when it is given.
  Future<void> _allow({bool quiet = false}) async {
    final leave = await widget.onAllowNotifications!();
    if (!mounted || (leave.allowed && quiet)) return;
    final browser = widget.browser;
    _say(
      leave.allowed
          ? context.t(browser ? 'notifications.allowed' : 'notifications.allowed_device', {'brand': Brand.name})
          : [
              context.t(browser ? 'notifications.not_allowed' : 'notifications.not_allowed_device', {'brand': Brand.name}),
              ?leave.why,
            ].join(' '),
      kind: leave.allowed ? NoticeKind.info : NoticeKind.warning,
    );
  }

  Future<void> _route(NotificationEvent event, String name, bool on) async {
    final host = _host;
    if (host == null) return;
    // Turning this device's notices on is when the person is asked, in the click.
    if (on && name == 'desktop' && widget.onAllowNotifications != null) unawaited(_allow(quiet: true));
    final names = [
      for (final each in event.notifiers) if (each != name) each,
      if (on) name,
    ];
    try {
      await host.route(event.id, names);
    } on Object catch (error) {
      if (mounted) _say(context.t('notifications.route_failed', {'why': hostWords(error)}));
    }
  }

  Future<void> _add() async {
    final host = _host;
    if (host == null) return;
    await showFormDialog<void>(context, builder: (_, guard) => AddNotifierDialog(controller: host, guard: guard));
  }

  Future<void> _edit(NotifierRow row) async {
    final host = _host;
    if (host == null) return;
    await showFormDialog<void>(context, builder: (_, guard) => AddNotifierDialog(controller: host, editing: row, guard: guard));
  }

  Future<void> _remove(NotifierRow row) async {
    final host = _host;
    if (host == null) return;
    if (!await confirmRemoval(
      context,
      title: context.t('notifications.remove_title', {'name': row.name}),
      body: context.t('notifications.remove_body'),
      confirmLabel: context.t('notifications.remove'),
      cancelLabel: context.t('common.cancel'),
      dialogKey: const Key('remove-notifier'),
      cancelKey: null,
      confirmKey: const Key('remove-notifier-confirm'),
    )) {
      return;
    }
    try {
      await host.remove(row.name);
    } on Object catch (error) {
      if (mounted) _say(context.t('notifications.remove_failed', {'name': row.name, 'why': hostWords(error)}));
    }
  }

  Future<void> _test(NotifierRow row) async {
    final result = await _host!.test(row.name);
    if (!mounted) return;
    _say(
      result.ok ? context.t('notifications.test_sent') : context.t('notifications.test_failed', {'why': result.why ?? ''}),
      kind: result.ok ? NoticeKind.info : NoticeKind.error,
    );
  }

  String _eventTitle(NotificationEvent event) => AppText.of(context).maybe('notifications.event.${event.id}') ?? event.title;

  String _label(NotifierRow? row, String name) => name == 'desktop' ? context.t('notifications.desktop') : (row?.title ?? name);

  @override
  Widget build(BuildContext context) {
    final host = _host;
    final muted = Theme.of(context).textTheme.bodySmall?.copyWith(color: Theme.of(context).colorScheme.onSurfaceVariant);
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      Padding(padding: const EdgeInsets.fromLTRB(4, 0, 4, 16), child: Text(context.t('notifications.intro'), style: muted)),
      if (host == null)
        Padding(
          padding: const EdgeInsets.only(bottom: 12),
          child: Text(context.t('notifications.no_host'), key: const Key('notifications-no-host'), style: muted),
        )
      else
        ListenableBuilder(listenable: host, builder: (context, _) => _hosted(context, host)),
      if (widget.onAllowNotifications != null)
        SettingsGroup(title: context.t(widget.browser ? 'notifications.browser' : 'notifications.device'), children: [
          SettingsRow(
            title: context.t('notifications.allow'),
            description: context.t(widget.browser ? 'notifications.allow_description' : 'notifications.allow_description_device'),
            machine: true,
            control: TextButton(
              key: const Key('settings-allow-notifications'),
              onPressed: () => unawaited(_allow()),
              child: Text(context.t('notifications.allow_button')),
            ),
          ),
        ]),
    ]);
  }

  Widget _hosted(BuildContext context, NotificationsController host) {
    final scheme = Theme.of(context).colorScheme;
    final names = [for (final row in host.notifiers) row.name];
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      if (host.problem case final problem?)
        Padding(
          padding: const EdgeInsets.only(bottom: 12),
          child: Text(problem, key: const Key('notifications-problem'), style: TextStyle(color: scheme.error)),
        ),
      SettingsGroup(
        key: const Key('notification-events'),
        title: context.t('notifications.events'),
        children: [
          if (host.events.isEmpty)
            SettingsRow(title: host.loading ? context.t('notifications.loading') : context.t('notifications.events_help')),
          for (final event in host.events) _eventRow(event, host, names),
        ],
      ),
      SettingsGroup(
        key: const Key('notification-notifiers'),
        title: context.t('notifications.notifiers'),
        trailing: TextButton.icon(
          key: const Key('add-notifier'),
          onPressed: host.loading || host.providers.isEmpty ? null : () => unawaited(_add()),
          icon: const Icon(Icons.add, size: 18),
          label: Text(context.t('notifications.add')),
        ),
        children: [
          if (host.notifiers.isEmpty) SettingsRow(title: context.t('notifications.loading'), description: context.t('notifications.notifiers_help')),
          for (final row in host.notifiers) _notifierRow(row, host),
        ],
      ),
    ]);
  }

  Widget _eventRow(NotificationEvent event, NotificationsController host, List<String> names) {
    return SettingsRow(
      key: Key('notification-event ${event.id}'),
      title: _eventTitle(event),
      control: event.notifiers.isEmpty ? Text(context.t('notifications.off'), key: Key('notification-off ${event.id}')) : null,
      below: Wrap(spacing: 8, runSpacing: 4, children: [
        for (final name in names)
          FilterChip(
            key: Key('notification-route ${event.id} $name'),
            label: Text(_label(host.named(name), name)),
            selected: event.notifiers.contains(name),
            onSelected: (on) => unawaited(_route(event, name, on)),
          ),
      ]),
    );
  }

  Widget _notifierRow(NotifierRow row, NotificationsController host) {
    final scheme = Theme.of(context).colorScheme;
    final result = host.testOf(row.name);
    final testing = host.isTesting(row.name);
    final description = row.name == 'desktop' ? context.t('notifications.desktop_description') : providerHelp(context, row.provider, row.help);
    final again = row.enterAgain;
    final properties = row.schema?['properties'];
    String titleOf(String name) {
      final field = properties is Map ? properties[name] : null;
      final title = field is Map ? field['title'] : null;
      return title is String ? title : name;
    }

    final state = row.ready
        ? context.t('notifications.ready')
        : again != null
        ? '${titleOf(again.member)}: ${context.t('form.enterAgain', {'setting': titleOf(again.setting)})}'
        : row.state;
    return SettingsRow(
      key: Key('notifier ${row.name}'),
      title: row.name == 'desktop' ? context.t('notifications.desktop') : row.name,
      leading: Icon(row.name == 'desktop' ? Icons.desktop_windows_outlined : Icons.notifications_outlined, size: 24),
      description: [
        if (row.name != 'desktop') providerTitle(context, row.provider, row.title),
        ?description,
        state,
        if (row.replies) context.t('notifications.replies'),
        if (row.origin != null && !row.removable && row.name != 'desktop') context.t('notifications.from_layer', {'layer': row.origin}),
      ].join(' · '),
      below: testing
          ? const LinearProgressIndicator(key: Key('notifier-testing'))
          : result == null
              ? null
              : Text(
                  result.ok ? context.t('notifications.test_sent') : context.t('notifications.test_failed', {'why': result.why ?? ''}),
                  key: Key('notifier-test-result ${row.name}'),
                  style: TextStyle(color: result.ok ? scheme.primary : scheme.error),
                ),
      control: Row(mainAxisSize: MainAxisSize.min, children: [
        OutlinedButton(
          key: Key('notifier-test ${row.name}'),
          onPressed: testing ? null : () => unawaited(_test(row)),
          child: Text(context.t('notifications.test')),
        ),
        if (row.removable) ...[
          IconButton(
            key: Key('notifier-edit ${row.name}'),
            tooltip: context.t('notifications.edit'),
            icon: const Icon(Icons.edit_outlined, size: 20),
            onPressed: testing ? null : () => unawaited(_edit(row)),
          ),
          IconButton(
            key: Key('notifier-remove ${row.name}'),
            tooltip: context.t('notifications.remove'),
            icon: Icon(Icons.delete_outline, size: 20, color: scheme.error),
            onPressed: testing ? null : () => unawaited(_remove(row)),
          ),
        ],
      ]),
    );
  }
}

/// The members of [schema] that are secrets: the host keeps them and never writes them to canoa.cfg.
Set<String> _secretKeys(Map<String, Object?> schema) => {
  for (final MapEntry(:key, :value) in schemaProperties(schema).entries)
    if (value is Map && (value['writeOnly'] == true || value['x-sensitive'] == true)) key,
};

/// Adds or edits one notifier from a provider the host offers: its name, the kind and the form that kind's schema describes.
class AddNotifierDialog extends StatefulWidget {
  const AddNotifierDialog({super.key, required this.controller, this.editing, this.guard});

  final NotificationsController controller;
  final NotifierRow? editing;

  /// Told whether something was written or changed, and whether the notifier is being saved.
  final DialogGuard? guard;

  @override
  State<AddNotifierDialog> createState() => _AddNotifierDialogState();
}

class _AddNotifierDialogState extends State<AddNotifierDialog> {
  final _name = TextEditingController();
  final _values = <String, Map<String, Object?>>{};

  /// The controller of each provider's form, by the provider's id.
  final _forms = <String, SharedFormController>{};
  String? _providerId;
  int _generation = 0;
  String? _problem;
  bool _saving = false;

  /// A member of the provider's form was changed, or another kind chosen.
  bool _touched = false;

  @override
  void initState() {
    super.initState();
    widget.guard
      ?..dirty = (() => _touched || (widget.editing == null && _name.text.trim().isNotEmpty))
      ..busy = (() => _saving);
    final editing = widget.editing;
    if (editing != null) {
      _name.text = editing.name;
      _providerId = editing.provider;
      _values[editing.provider] = Map.of(editing.settings);
    }
  }

  @override
  void dispose() {
    _name.dispose();
    for (final controller in _forms.values) {
      controller.dispose();
    }
    super.dispose();
  }

  NotifierProvider? get _provider {
    final all = widget.controller.providers;
    final found = all.where((each) => each.id == _providerId).firstOrNull;
    if (found != null) return found;
    final editing = widget.editing;
    if (editing != null) {
      return NotifierProvider(
        id: editing.provider,
        title: editing.title,
        help: editing.help,
        schema: editing.schema,
        form: editing.form,
      );
    }
    return all.firstOrNull;
  }

  Future<void> _submit() async {
    final editing = widget.editing;
    final name = editing?.name ?? _name.text.trim();
    if (editing == null) {
      if (name.isEmpty) return setState(() => _problem = context.t('notifications.name_missing'));
      if (!RegExp(r'^[a-z0-9_-]{1,32}$').hasMatch(name)) return setState(() => _problem = context.t('notifications.name_bad'));
      if (name == 'desktop' || widget.controller.named(name) != null) return setState(() => _problem = context.t('notifications.name_taken'));
    }
    final provider = _provider;
    if (provider == null) return setState(() => _problem = context.t('notifications.no_kind'));
    final schema = provider.schema ?? const <String, Object?>{};
    final typed = _values[provider.id] ?? const <String, Object?>{};
    final controller = _forms.putIfAbsent(provider.id, SharedFormController.new);
    if (schema.isNotEmpty && !controller.check()) return setState(() => _problem = context.t('form.fix'));
    final all = schema.isEmpty ? typed : controller.values();
    final secrets = _secretKeys(schema);
    setState(() {
      _problem = null;
      _saving = true;
    });
    try {
      await widget.controller.save(
        name,
        provider.id,
        {for (final MapEntry(:key, :value) in all.entries) if (!secrets.contains(key)) key: value},
        {for (final MapEntry(:key, :value) in all.entries) if (secrets.contains(key) && value is String) key: value},
      );
      if (mounted) Navigator.of(context).pop();
    } on ControlFailed catch (error) {
      if (!mounted) return;
      final refused = error.field;
      if (refused != null) _forms[provider.id]?.refuse(refused, AppText.of(context));
      setState(() => _problem = refused == null ? error.message : context.t('form.fix'));
    } on Object catch (error) {
      if (mounted) setState(() => _problem = '$error');
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final editing = widget.editing;
    final providers = widget.controller.providers;
    final provider = _provider;
    final choices = [
      if (provider != null && !providers.any((each) => each.id == provider.id)) provider,
      ...providers,
    ];
    final schema = provider?.schema ?? const <String, Object?>{};
    final form = provider?.form ?? const <String, Object?>{};
    return ShellDialog(
      key: const Key('add-notifier-dialog'),
      title: editing == null ? context.t('notifications.add_title') : context.t('notifications.edit_title', {'name': editing.name}),
      body: Padding(
          // Room for the label over the first box, which the scroll would cut.
          padding: const EdgeInsets.only(top: 8),
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            TextField(
              key: const Key('notifier-name'),
              controller: _name,
              readOnly: _saving || editing != null,
              decoration: InputDecoration(
                labelText: context.t('notifications.name'),
                helperText: editing != null ? null : context.t('notifications.name_help'),
              ),
              textInputAction: TextInputAction.next,
            ),
            const SizedBox(height: 12),
            DropdownButtonFormField<String>(
              key: const Key('notifier-kind-picker'),
              isExpanded: true,
              initialValue: provider?.id,
              decoration: InputDecoration(labelText: context.t('notifications.kind')),
              items: [for (final each in choices) DropdownMenuItem<String>(value: each.id, child: Text(providerTitle(context, each.id, each.title)))],
              onChanged: _saving || editing != null
                  ? null
                  : (id) => setState(() {
                        _providerId = id;
                        _touched = true;
                        _generation++;
                        _problem = null;
                      }),
            ),
            if (providerHelp(context, provider?.id ?? '', provider?.help) case final help?)
              Padding(padding: const EdgeInsets.only(top: 6), child: Text(help, style: Theme.of(context).textTheme.bodySmall)),
            if (provider != null && schema.isNotEmpty) ...[
              const SizedBox(height: 8),
              SharedForm(
                key: ValueKey('notifier-${provider.id}-$_generation'),
                controller: _forms.putIfAbsent(provider.id, SharedFormController.new),
                schema: schema,
                form: form,
                values: _values[provider.id] ?? const {},
                textPrefix: 'notifications.provider.${provider.id}',
                unsetChoice: true,
                onChanged: (values) {
                  _values[provider.id] = values;
                  _touched = true;
                },
                onSubmitted: (_) => unawaited(_submit()),
              ),
            ],
            if (_problem != null) ...[
              const SizedBox(height: 10),
              Text(_problem!, key: const Key('add-notifier-problem'), style: Theme.of(context).textTheme.bodySmall?.copyWith(color: Theme.of(context).colorScheme.error)),
            ],
          ]),
        ),
      actions: [
        TextButton(onPressed: _saving ? null : () => Navigator.of(context).pop(), child: Text(context.t('common.cancel'))),
        FilledButton(
          key: const Key('add-notifier-submit'),
          onPressed: _saving || provider == null ? null : _submit,
          child: Text(
            editing == null
                ? (_saving ? context.t('notifications.adding') : context.t('notifications.add_submit'))
                : (_saving ? context.t('notifications.saving') : context.t('notifications.save')),
          ),
        ),
      ],
    );
  }
}

/// What a notifier provider is called: the app's own word for it when it has one, else the title the provider gives.
String providerTitle(BuildContext context, String id, String title) => AppText.of(context).maybe('notifications.provider.$id') ?? title;

/// What a notifier provider says of itself: the app's own words for it when it has them, else the help the provider gives.
String? providerHelp(BuildContext context, String id, String? help) => AppText.of(context).maybe('notifications.provider.$id.help') ?? help;
