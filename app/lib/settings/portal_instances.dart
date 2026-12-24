import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../desktop/control_client.dart' show ControlFailed, hostWords;
import '../forms/shared_form.dart';
import '../l10n/app_text.dart';
import '../shell/confirm_remove.dart';
import 'settings_row.dart';

/// What the app asks the host with: `portal/instances`, `portal/stop`, `portal/remove`, `portal/settings` and `portal/settings_set`.
typedef PortalCall = Future<Object?> Function(String method, Map<String, Object?> params);

Map<String, Object?> _map(Object? value) => value is Map ? value.cast<String, Object?>() : const {};

/// One thing that keeps a person's host busy.
final class PortalHold {
  const PortalHold({required this.kind, required this.count, this.detail});

  factory PortalHold.read(Map<Object?, Object?> raw) => PortalHold(
    kind: '${raw['kind']}',
    count: raw['count'] is int ? raw['count'] as int : 1,
    detail: raw['detail'] is String ? raw['detail'] as String : null,
  );

  final String kind;
  final int count;
  final String? detail;
}

/// One person's instance, as the portal's controller lists it.
final class PortalInstance {
  const PortalInstance({
    required this.person,
    required this.name,
    required this.slot,
    required this.state,
    required this.storage,
    this.exitCode,
    this.storageBytes,
    this.busy,
    this.idleSeconds,
    this.holds = const [],
    this.detail,
  });

  factory PortalInstance.read(Map<Object?, Object?> raw) => PortalInstance(
    person: '${raw['person']}',
    name: '${raw['name']}',
    slot: raw['slot'] is int ? raw['slot'] as int : 0,
    state: '${raw['state']}',
    storage: raw['storage'] == true,
    exitCode: raw['exit_code'] is int ? raw['exit_code'] as int : null,
    storageBytes: raw['storage_bytes'] is int ? raw['storage_bytes'] as int : null,
    busy: raw['busy'] is bool ? raw['busy'] as bool : null,
    idleSeconds: raw['idle_seconds'] is int ? raw['idle_seconds'] as int : null,
    holds: [
      for (final each in raw['holds'] as List<Object?>? ?? const [])
        if (each is Map<Object?, Object?>) PortalHold.read(each),
    ],
    detail: raw['detail'] is String ? raw['detail'] as String : null,
  );

  final String person, name, state;
  final int slot;

  /// Whether the controller keeps files of the person's.
  final bool storage;
  final int? exitCode, storageBytes, idleSeconds;
  final bool? busy;
  final List<PortalHold> holds;
  final String? detail;

  /// Whether there is a host to end.
  bool get up => state == 'running' || state == 'starting' || state == 'stopping';
}

/// A provider of the controller kind the portal can name, with the form of its own settings.
final class PortalControllerKind {
  const PortalControllerKind({required this.id, required this.schema});

  factory PortalControllerKind.read(Map<Object?, Object?> raw) => PortalControllerKind(id: '${raw['id']}', schema: _map(raw['schema']));

  final String id;
  final Map<String, Object?> schema;
}

/// The people's hosts the portal runs and the settings that name how it runs them: everything here is the host's, drawn from what
/// `portal/instances` and `portal/settings` answer and written through `portal/settings_set` to the portal's own canoa.cfg. The
/// portal reads that file when it starts, so [restartPending] is true once something was written.
class PortalInstances extends ChangeNotifier {
  PortalInstances(this._call);

  final PortalCall _call;

  bool _disposed = false, _loading = false, _loaded = false, _configured = false, _saving = false, _restartPending = false;
  String? _problem, _portalProblem, _settingsProblem, _file;
  String _controllerId = 'system', _controllerTitle = '';
  String? _controllerDetail;
  List<String> _storage = const [];
  Map<String, Object?> _limits = const {};
  List<PortalInstance> _instances = const [];
  Map<String, Object?> _portalSchema = const {}, _portalValues = const {}, _instancesSchema = const {}, _instancesValues = const {}, _controllerSettings = const {};
  List<PortalControllerKind> _kinds = const [];

  bool get loading => _loading;
  bool get loaded => _loaded;
  bool get saving => _saving;
  bool get restartPending => _restartPending;

  /// Whether any file the portal reads holds a `[portal]` table.
  bool get configured => _configured;

  /// Why the host could not be asked, in its words (a grant it lacks, a build with no portal).
  String? get problem => _problem;

  /// Why the portal's settings or its controller cannot be used, in the host's words.
  String? get portalProblem => _portalProblem ?? _settingsProblem;

  /// The file a change is written to.
  String? get file => _file;
  String get controllerId => _controllerId;
  String get controllerTitle => _controllerTitle;
  String? get controllerDetail => _controllerDetail;

  /// The storage modes the controller gives.
  List<String> get storageModes => _storage;

  /// What one instance may use: `cpu_millis`, `memory_bytes` and `pids`.
  Map<String, Object?> get limits => _limits;
  List<PortalInstance> get instances => _instances;
  Map<String, Object?> get portalSchema => _portalSchema;
  Map<String, Object?> get portalValues => _portalValues;

  /// The members of `[portal.instances]` the page edits, `controller` among them.
  Map<String, Object?> get instancesSchema => _instancesSchema;
  Map<String, Object?> get instancesValues => _instancesValues;

  /// `[portal.instances.settings]` as the file holds it.
  Map<String, Object?> get controllerSettings => _controllerSettings;
  List<PortalControllerKind> get kinds => _kinds;

  PortalControllerKind? kind(String id) => _kinds.where((each) => each.id == id).firstOrNull;

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }

  @override
  void notifyListeners() {
    if (!_disposed) super.notifyListeners();
  }

  /// Reads the instances and the settings.
  Future<void> load() async {
    _loading = true;
    notifyListeners();
    try {
      final listed = _map(await _call('portal/instances', const {}));
      final settings = _map(await _call('portal/settings', const {}));
      _configured = listed['configured'] == true;
      _portalProblem = listed['problem'] is String ? listed['problem'] as String : null;
      final controller = _map(listed['controller']);
      _controllerId = controller['id'] is String ? controller['id'] as String : '${_map(_map(settings['instances'])['values'])['controller'] ?? 'system'}';
      _controllerTitle = controller['title'] is String ? controller['title'] as String : _controllerId;
      _controllerDetail = controller['detail'] is String ? controller['detail'] as String : null;
      _storage = [for (final each in controller['storage'] as List<Object?>? ?? const []) '$each'];
      _limits = _map(listed['limits']);
      _instances = [
        for (final each in listed['instances'] as List<Object?>? ?? const [])
          if (each is Map<Object?, Object?>) PortalInstance.read(each),
      ];
      _file = settings['file'] is String ? settings['file'] as String : null;
      _settingsProblem = settings['problem'] is String ? settings['problem'] as String : null;
      _portalSchema = _map(_map(settings['portal'])['schema']);
      _portalValues = _map(_map(settings['portal'])['values']);
      _instancesSchema = _map(_map(settings['instances'])['schema']);
      _instancesValues = _map(_map(settings['instances'])['values']);
      _controllerSettings = _map(settings['settings']);
      _kinds = [
        for (final each in settings['controllers'] as List<Object?>? ?? const [])
          if (each is Map<Object?, Object?>) PortalControllerKind.read(each),
      ];
      _problem = null;
      if (!_loaded) _epoch++;
      _loaded = true;
    } on ControlFailed catch (error) {
      _problem = error.message;
    } on Object catch (error) {
      _problem = hostWords(error);
    } finally {
      _loading = false;
      notifyListeners();
    }
  }

  /// Changes when what the forms start from does: the first read, and a write the host took. A read after ending an instance
  /// leaves it, so what the person is typing stays.
  int get epoch => _epoch;
  int _epoch = 0;

  /// Ends [name]'s instance, busy or not; the person's files stay. Null when it was ended, else why not in the host's words.
  Future<String?> stop(String name) => _act('portal/stop', name);

  /// Ends [name]'s instance and deletes the person's files. Null when it was done, else why not in the host's words.
  Future<String?> remove(String name) => _act('portal/remove', name);

  Future<String?> _act(String method, String name) async {
    try {
      await _call(method, {'name': name});
      await load();
      return null;
    } on ControlFailed catch (error) {
      return error.message;
    } on Object catch (error) {
      return hostWords(error);
    }
  }

  /// Writes the three forms to the portal's file. Null when the host took them, else why not in its words.
  Future<String?> save({required Map<String, Object?> portal, required Map<String, Object?> instances, required Map<String, Object?> settings}) async {
    _saving = true;
    notifyListeners();
    try {
      await _call('portal/settings_set', {'portal': portal, 'instances': instances, 'settings': settings});
      _restartPending = true;
      _saving = false;
      _epoch++;
      await load();
      return null;
    } on ControlFailed catch (error) {
      return error.message;
    } on Object catch (error) {
      return hostWords(error);
    } finally {
      _saving = false;
      notifyListeners();
    }
  }
}

/// Settings, Portal: the people's hosts the portal runs, ended or removed with their files, and the settings that name its
/// controller, drawn from the form the controller describes.
class PortalSection extends StatefulWidget {
  const PortalSection({super.key, required this.portal});

  final PortalInstances portal;

  @override
  State<PortalSection> createState() => _PortalSectionState();
}

class _PortalSectionState extends State<PortalSection> {
  Map<String, Object?> _portal = const {}, _instances = const {}, _settings = const {};
  final _portalForm = SharedFormController(), _instancesForm = SharedFormController();
  var _settingsForm = SharedFormController();
  String _controller = 'system';
  int _generation = 0, _seen = -1;
  String? _note;

  @override
  void initState() {
    super.initState();
    if (!widget.portal.loaded && !widget.portal.loading) unawaited(widget.portal.load());
    widget.portal.addListener(_reseed);
    if (widget.portal.loaded) _adopt();
  }

  @override
  void dispose() {
    widget.portal.removeListener(_reseed);
    _portalForm.dispose();
    _instancesForm.dispose();
    _settingsForm.dispose();
    super.dispose();
  }

  /// The forms start from what the host answered, once, and again after a write or a reload brings new values.
  void _reseed() {
    final host = widget.portal;
    if (!mounted || !host.loaded || host.saving || host.loading || _seen == host.epoch) return;
    setState(_adopt);
  }

  void _adopt() {
    final host = widget.portal;
    _seen = host.epoch;
    _portal = host.portalValues;
    _instances = host.instancesValues;
    _controller = host.controllerId;
    _settings = host.controllerSettings;
    _generation++;
  }

  AppText get _text => AppText.of(context);

  void _say(String? problem) {
    if (mounted) setState(() => _note = problem);
  }

  Future<void> _stop(PortalInstance instance) async {
    final text = _text;
    final sure = await confirmRemoval(
      context,
      title: text('portal.stop_title', {'name': instance.name}),
      body: text(instance.busy == true ? 'portal.stop_busy_body' : 'portal.stop_body'),
      confirmLabel: text('portal.stop'),
      cancelLabel: text('common.cancel'),
      dialogKey: const Key('portal-stop-dialog'),
      cancelKey: const Key('portal-stop-cancel'),
      confirmKey: const Key('portal-stop-confirm'),
    );
    if (sure && mounted) _say(await widget.portal.stop(instance.name));
  }

  Future<void> _remove(PortalInstance instance) async {
    final text = _text;
    final sure = await confirmRemoval(
      context,
      title: text('portal.remove_title', {'name': instance.name}),
      body: text('portal.remove_body'),
      confirmLabel: text('portal.remove'),
      cancelLabel: text('common.cancel'),
      dialogKey: const Key('portal-remove-dialog'),
      cancelKey: const Key('portal-remove-cancel'),
      confirmKey: const Key('portal-remove-confirm'),
    );
    if (sure && mounted) _say(await widget.portal.remove(instance.name));
  }

  Future<void> _save() async {
    final host = widget.portal;
    final text = _text;
    final controllerSchema = host.kind(_controller)?.schema ?? const <String, Object?>{};
    // Every form says what is wrong with it, not only the first.
    final fine = [_portalForm.check(), _instancesForm.check(), controllerSchema.isEmpty || _settingsForm.check()];
    if (fine.contains(false)) return _say(text('form.fix'));
    setState(() => _note = null);
    final why = await host.save(
      portal: _portalForm.values(),
      instances: {..._instancesForm.values(), 'controller': _controller},
      settings: controllerSchema.isEmpty ? const {} : _settingsForm.values(),
    );
    if (mounted) setState(() => _note = why ?? text('portal.saved'));
  }

  /// The schema of `[portal.instances]` with the choice of controller taken out: it is made above, from the controllers listed.
  Map<String, Object?> _withoutController(Map<String, Object?> schema) {
    final properties = {...schemaProperties(schema)}..remove('controller');
    final required = [for (final key in schemaRequired(schema)) if (key != 'controller') key];
    return {...schema, 'properties': properties, 'required': required};
  }

  String _span(int seconds) {
    final text = _text;
    if (seconds < 90) return text('portal.seconds', {'count': seconds});
    if (seconds < 5400) return text('portal.minutes', {'count': (seconds / 60).round()});
    return text('portal.hours', {'count': (seconds / 3600).round()});
  }

  String _size(int bytes) {
    final text = _text;
    if (bytes >= 1 << 30) return text('portal.gib', {'size': (bytes / (1 << 30)).toStringAsFixed(1)});
    return text('portal.mib', {'size': (bytes / (1 << 20)).round()});
  }

  String _describe(PortalInstance instance) {
    final text = _text;
    return [
      text('portal.state.${instance.state}'),
      if (instance.exitCode != null) text('portal.exit_code', {'code': instance.exitCode!}),
      if (instance.busy == true)
        '${text('portal.busy')}: ${[for (final hold in instance.holds) '${text('portal.hold.${hold.kind}')} ×${hold.count}'].join(', ')}'
      else if (instance.busy == false && instance.idleSeconds != null)
        text('portal.idle', {'time': _span(instance.idleSeconds!)}),
      instance.storage ? (instance.storageBytes == null ? text('portal.files_kept') : text('portal.files_kept_size', {'size': _size(instance.storageBytes!)})) : text('portal.no_files'),
      text('portal.slot', {'slot': instance.slot}),
      ?instance.detail,
    ].join(' · ');
  }

  Widget _people(BuildContext context, PortalInstances host) {
    final text = _text;
    final scheme = Theme.of(context).colorScheme;
    return SettingsGroup(
      key: const Key('portal-people'),
      title: text('portal.people'),
      trailing: IconButton(key: const Key('portal-refresh'), tooltip: text('portal.refresh'), icon: const Icon(Icons.refresh), onPressed: host.loading ? null : () => unawaited(host.load())),
      children: [
        if (!host.configured)
          SettingsRow(title: text('portal.not_configured'), description: text('portal.not_configured_help', {'file': host.file ?? ''}))
        else if (host.instances.isEmpty)
          SettingsRow(title: text('portal.none'), description: host.portalProblem)
        else
          for (final instance in host.instances)
            SettingsRow(
              key: Key('portal-instance-${instance.name}'),
              title: instance.name,
              leading: Icon(instance.up ? Icons.dns : Icons.dns_outlined, size: 24, color: instance.up ? scheme.primary : null),
              description: _describe(instance),
              control: Row(mainAxisSize: MainAxisSize.min, children: [
                OutlinedButton(
                  key: Key('portal-stop-${instance.name}'),
                  onPressed: instance.up ? () => unawaited(_stop(instance)) : null,
                  child: Text(text('portal.stop')),
                ),
                IconButton(
                  key: Key('portal-remove-${instance.name}'),
                  tooltip: text('portal.remove'),
                  icon: Icon(Icons.delete_outline, size: 20, color: scheme.error),
                  onPressed: () => unawaited(_remove(instance)),
                ),
              ]),
            ),
        if (host.configured && host.portalProblem != null && host.instances.isNotEmpty)
          Padding(padding: const EdgeInsets.all(16), child: Text(host.portalProblem!, key: const Key('portal-instances-problem'), style: TextStyle(color: scheme.error))),
      ],
    );
  }

  Widget _controllerGroup(BuildContext context, PortalInstances host) {
    final text = _text;
    final scheme = Theme.of(context).colorScheme;
    final ids = [for (final kind in host.kinds) kind.id];
    final chosen = ids.contains(_controller) ? _controller : null;
    final controllerSchema = host.kind(_controller)?.schema ?? const <String, Object?>{};
    final limits = host.limits;
    final cpu = limits['cpu_millis'], memory = limits['memory_bytes'], pids = limits['pids'];
    return SettingsGroup(
      key: const Key('portal-controller'),
      title: text('portal.controller'),
      children: [
        SettingsRow(
          title: text('portal.controller_choice'),
          description: [
            if (host.controllerTitle.isNotEmpty && host.controllerId == _controller) host.controllerTitle,
            ?host.controllerDetail,
            if (host.storageModes.isNotEmpty) text('portal.storage_modes', {'modes': host.storageModes.map((mode) => text('portal.storage.$mode')).join(', ')}),
          ].join(' · '),
          control: DropdownButton<String>(
            key: const Key('portal-controller-pick'),
            value: chosen,
            hint: Text(_controller),
            items: [for (final id in ids) DropdownMenuItem(value: id, child: Text(id))],
            onChanged: host.saving
                ? null
                : (id) => setState(() {
                      _controller = id ?? _controller;
                      _settings = id == host.controllerId ? host.controllerSettings : const {};
                      _settingsForm.dispose();
                      _settingsForm = SharedFormController();
                      _generation++;
                    }),
          ),
        ),
        if (cpu is int && memory is int && pids is int)
          SettingsRow(
            key: const Key('portal-limits'),
            title: text('portal.limits'),
            description: text('portal.limits_each', {'cpu': (cpu / 1000).toStringAsFixed(cpu % 1000 == 0 ? 0 : 1), 'memory': _size(memory), 'pids': pids}),
          ),
        if (controllerSchema.isNotEmpty)
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 4, 16, 12),
            child: SharedForm(
              key: ValueKey('portal-controller-$_controller-$_generation'),
              controller: _settingsForm,
              schema: controllerSchema,
              values: _settings,
              unsetChoice: true,
              onChanged: (values) => _settings = values,
            ),
          )
        else
          Padding(padding: const EdgeInsets.fromLTRB(16, 0, 16, 12), child: Text(text('portal.no_settings'), key: const Key('portal-no-settings'), style: TextStyle(color: scheme.onSurfaceVariant))),
      ],
    );
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.portal,
    builder: (context, _) {
      final host = widget.portal;
      final text = _text;
      final scheme = Theme.of(context).colorScheme;
      final muted = Theme.of(context).textTheme.bodyMedium?.copyWith(color: scheme.onSurfaceVariant);
      return Column(key: const Key('portal-section'), crossAxisAlignment: CrossAxisAlignment.start, children: [
        Text(text('portal.intro'), style: muted),
        const SizedBox(height: 12),
        if (host.problem case final problem?)
          Padding(padding: const EdgeInsets.only(bottom: 12), child: Text(problem, key: const Key('portal-problem'), style: TextStyle(color: scheme.error))),
        if (host.loading && !host.loaded) const Padding(padding: EdgeInsets.all(12), child: LinearProgressIndicator()),
        if (host.loaded) ...[
          _people(context, host),
          _controllerGroup(context, host),
          SettingsGroup(
            key: const Key('portal-instances-settings'),
            title: text('portal.instance_settings'),
            children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 4, 16, 12),
                child: SharedForm(
                  key: ValueKey('portal-instances-$_generation'),
                  controller: _instancesForm,
                  schema: _withoutController(host.instancesSchema),
                  values: _instances,
                  textPrefix: 'portal.instances',
                  unsetChoice: true,
                  onChanged: (values) => _instances = values,
                ),
              ),
            ],
          ),
          SettingsGroup(
            key: const Key('portal-timing'),
            title: text('portal.timing'),
            children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 4, 16, 12),
                child: SharedForm(
                  key: ValueKey('portal-form-$_generation'),
                  controller: _portalForm,
                  schema: host.portalSchema,
                  values: _portal,
                  textPrefix: 'portal.form',
                  unsetChoice: true,
                  onChanged: (values) => _portal = values,
                ),
              ),
            ],
          ),
          Row(children: [
            FilledButton(key: const Key('portal-save'), onPressed: host.saving ? null : () => unawaited(_save()), child: Text(host.saving ? text('portal.saving') : text('portal.save'))),
            const SizedBox(width: 12),
            if (host.file != null) Expanded(child: Text(text('portal.writes_to', {'file': host.file!}), key: const Key('portal-file'), style: Theme.of(context).textTheme.bodySmall?.copyWith(color: scheme.onSurfaceVariant))),
          ]),
          if (_note case final note?)
            Padding(
              padding: const EdgeInsets.only(top: 8),
              child: Text(note, key: const Key('portal-note'), style: TextStyle(color: note == text('portal.saved') ? scheme.primary : scheme.error)),
            ),
          if (host.restartPending)
            Card(
              key: const Key('portal-restart-note'),
              margin: const EdgeInsets.only(top: 12),
              child: Padding(padding: const EdgeInsets.all(12), child: Text(text('portal.restart_note'))),
            ),
        ],
      ]);
    },
  );
}
