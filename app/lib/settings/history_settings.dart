import 'dart:async';

import 'package:caney/shell.dart' show NoticeKind, ShellNotices;
import 'package:material_ui/material_ui.dart';

import '../desktop/control_client.dart' show ControlFailed;
import '../forms/schema_fields.dart';
import '../l10n/app_text.dart';
import 'settings_row.dart';

/// What the app asks the host with: the `history/*` methods and `config/change`.
typedef HistoryCall = Future<Object?> Function(String method, Map<String, Object?> params);

Map<Object?, Object?> _map(Object? value) => value is Map<Object?, Object?> ? value : const {};

String? _text(Object? value) => value is String ? value : null;

int _int(Object? value) => value is int ? value : 0;

/// A place sessions are kept, as `history/stores` lists it.
final class HistoryPlace {
  const HistoryPlace({
    required this.name,
    required this.primary,
    required this.provider,
    required this.title,
    required this.location,
    required this.status,
    required this.access,
    required this.foreign,
    required this.configured,
    this.why,
    this.sessions,
    this.bytes,
    this.notice,
  });

  factory HistoryPlace.read(Map<Object?, Object?> raw) => HistoryPlace(
    name: '${raw['name']}',
    primary: raw['primary'] == true,
    provider: '${raw['provider']}',
    title: _text(raw['title']) ?? '${raw['provider']}',
    location: _text(raw['location']) ?? '',
    status: '${raw['status']}',
    access: _text(raw['access']) ?? 'read_write',
    foreign: raw['foreign'] == true,
    configured: raw['configured'] == true,
    why: _text(raw['why']),
    sessions: raw['sessions'] is int ? raw['sessions'] as int : null,
    bytes: raw['bytes'] is int ? raw['bytes'] as int : null,
    notice: _text(raw['notice']),
  );

  final String name, provider, title, location, status, access;
  final bool primary, foreign, configured;

  /// Why the place could not be opened, in the host's words.
  final String? why, notice;
  final int? sessions, bytes;

  bool get open => status == 'open';
  bool get writable => access == 'read_write';
}

/// A kind of place the host offers, with the form of its settings.
final class HistoryProvider {
  const HistoryProvider({
    required this.id,
    required this.title,
    required this.summary,
    required this.location,
    required this.access,
    required this.foreign,
    required this.schema,
    required this.form,
  });

  factory HistoryProvider.read(Map<Object?, Object?> raw) => HistoryProvider(
    id: '${raw['id']}',
    title: _text(raw['title']) ?? '${raw['id']}',
    summary: _text(raw['summary']) ?? '',
    location: _text(raw['location']) ?? '',
    access: _text(raw['access']) ?? 'read_write',
    foreign: raw['foreign'] == true,
    schema: raw['schema'] is Map ? (raw['schema'] as Map).cast<String, Object?>() : const {},
    form: raw['form'] is Map ? (raw['form'] as Map).cast<String, Object?>() : const {},
  );

  final String id, title, summary, location, access;
  final bool foreign;
  final Map<String, Object?> schema, form;

  /// Whether a person can choose it as where their sessions are kept: it takes writes, and holds the host's own tables.
  bool get keepsSessions => access == 'read_write' && !foreign;
}

/// One recorded session, as `history/sessions` lists it: its title and folder, never what was said.
final class RecordedSession {
  const RecordedSession({required this.id, required this.harness, required this.title, required this.cwd, required this.updated, required this.bytes, required this.turns});

  factory RecordedSession.read(Map<Object?, Object?> raw) => RecordedSession(
    id: '${raw['id']}',
    harness: _text(raw['harness']) ?? '',
    title: _text(raw['title']) ?? '',
    cwd: _text(raw['cwd']) ?? '',
    updated: DateTime.fromMillisecondsSinceEpoch(_int(raw['updated']), isUtc: true),
    bytes: _int(raw['bytes']),
    turns: _int(raw['turns']),
  );

  final String id, harness, title, cwd;
  final DateTime updated;
  final int bytes, turns;
}

/// What `history/test` found.
final class HistoryTest {
  const HistoryTest({required this.ok, this.why, this.millis = 0});

  final bool ok;
  final String? why;
  final int millis;
}

/// What `history/copy` did, session by session.
final class HistoryCopy {
  const HistoryCopy({required this.imported, required this.skipped, required this.failed});

  factory HistoryCopy.read(Object? raw) {
    final answer = _map(raw);
    List<String> ids(String key) => [
      for (final each in answer[key] as List<Object?>? ?? const [])
        if (each is Map) '${each['title'] ?? each['id']}',
    ];
    return HistoryCopy(
      imported: ids('imported').length,
      skipped: ids('skipped').length,
      failed: [
        for (final each in answer['failed'] as List<Object?>? ?? const [])
          if (each is Map) '${each['title'] ?? each['id']}: ${each['why']}',
      ],
    );
  }

  final int imported, skipped;
  final List<String> failed;
}

/// Where sessions are kept and how: what `history/stores` lists, the recording settings, a test of a draft, and the moves of sessions
/// between places. Everything here is the host's: the page draws what it answers and writes `[host.history]` through `config/change`.
/// The host reads that table when it starts, so [restartPending] is true once something was written.
class HistorySettings extends ChangeNotifier {
  HistorySettings(this._call, {this.restart});

  final HistoryCall _call;

  /// Has the host start again, which applies the change; null where this page cannot.
  final Future<bool> Function()? restart;

  bool _disposed = false, _loading = false, _loaded = false, _restartPending = false, _recording = true, _writable = true;
  String? _problem, _notice;
  String _primary = '';
  int _maxSessionBytes = 0, _maxSessions = 0, _maxTotalBytes = 0, _attachmentBytes = 0;
  List<HistoryPlace> _places = const [];
  List<HistoryProvider> _providers = const [];

  bool get loading => _loading;
  bool get loaded => _loaded;
  bool get restartPending => _restartPending;
  String? get problem => _problem;

  /// What the person is told of the primary store: it is read-only, or it did not open.
  String? get notice => _notice;

  /// Whether sessions are being recorded now.
  bool get recording => _recording;

  /// Whether the host may change what the primary store holds.
  bool get writable => _writable;
  String get primaryName => _primary;
  int get maxSessionBytes => _maxSessionBytes;
  int get maxSessions => _maxSessions;
  int get maxTotalBytes => _maxTotalBytes;

  /// How many bytes a block may embed before its bytes are kept once, by digest, beside the lines.
  int get attachmentBytes => _attachmentBytes;
  List<HistoryPlace> get places => _places;
  List<HistoryProvider> get providers => _providers;

  HistoryPlace? get primary {
    for (final place in _places) {
      if (place.primary) return place;
    }
    return null;
  }

  /// The places other than the primary.
  List<HistoryPlace> get others => [
    for (final place in _places)
      if (!place.primary) place,
  ];

  /// The providers a person can keep their sessions in.
  List<HistoryProvider> get choosable => [
    for (final provider in _providers)
      if (provider.keepsSessions) provider,
  ];

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }

  @override
  void notifyListeners() {
    if (!_disposed) super.notifyListeners();
  }

  static String _failure(Object error) {
    if (error is ControlFailed) return error.message;
    return '$error';
  }

  /// Reads the places and the recording settings.
  Future<void> load() async {
    _loading = true;
    notifyListeners();
    try {
      final answer = _map(await _call('history/stores', const {}));
      _recording = answer['recording'] != false;
      _writable = answer['writable'] != false;
      _notice = _text(answer['notice']);
      _primary = '${answer['primary']}';
      final settings = _map(answer['settings']);
      _maxSessionBytes = _int(settings['max_session_bytes']);
      _maxSessions = _int(settings['max_sessions']);
      _maxTotalBytes = _int(settings['max_total_bytes']);
      _attachmentBytes = _int(settings['attachment_bytes']);
      _places = [
        for (final each in answer['stores'] as List<Object?>? ?? const [])
          if (each is Map<Object?, Object?>) HistoryPlace.read(each),
      ];
      _providers = [
        for (final each in answer['providers'] as List<Object?>? ?? const [])
          if (each is Map<Object?, Object?>) HistoryProvider.read(each),
      ];
      _problem = null;
      _loaded = true;
    } on Object catch (error) {
      _problem = _failure(error);
    } finally {
      _loading = false;
      notifyListeners();
    }
  }

  /// Makes `ops` in canoa.cfg. Returns what is wrong in the host's words, or null once it holds them.
  Future<String?> _write(List<Map<String, Object?>> ops) async {
    try {
      await _call('config/change', {'ops': ops});
      _restartPending = true;
      await load();
      return null;
    } on Object catch (error) {
      return _failure(error);
    }
  }

  /// Records sessions or not.
  Future<String?> setRecording({required bool on}) => _write([
    {'path': ['host', 'history', 'record'], 'value': on},
  ]);

  /// Sets one of the limits (`max_session_bytes`, `max_sessions`, `max_total_bytes`, `attachment_bytes`).
  Future<String?> setLimit(String key, int value) => _write([
    {'path': ['host', 'history', key], 'value': value},
  ]);

  /// Tries the place a draft names: opens it, writes a sample session and reads it back. Nothing is saved.
  Future<HistoryTest> test(String provider, Map<String, Object?> settings) async {
    try {
      final answer = _map(await _call('history/test', {'provider': provider, 'settings': settings}));
      return HistoryTest(ok: answer['ok'] == true, why: _text(answer['why']), millis: _int(answer['millis']));
    } on Object catch (error) {
      return HistoryTest(ok: false, why: _failure(error));
    }
  }

  /// Tries a place the configuration names.
  Future<HistoryTest> testPlace(String name) async {
    try {
      final answer = _map(await _call('history/test', {'name': name}));
      return HistoryTest(ok: answer['ok'] == true, why: _text(answer['why']), millis: _int(answer['millis']));
    } on Object catch (error) {
      return HistoryTest(ok: false, why: _failure(error));
    }
  }

  /// Keeps sessions in a place of [provider] with [settings] from the next start of the host. With [move] the sessions kept now are
  /// copied there first, and nothing is written to canoa.cfg when the copy fails. Returns what was copied, or what is wrong.
  Future<({HistoryCopy? copied, String? problem})> usePlace(String provider, Map<String, Object?> settings, {required bool move}) async {
    HistoryCopy? copied;
    if (move) {
      try {
        copied = HistoryCopy.read(await _call('history/copy', {
          'from': _primary,
          'to': {'provider': provider, 'settings': settings},
        }));
      } on Object catch (error) {
        return (copied: null, problem: _failure(error));
      }
      if (copied.failed.isNotEmpty) return (copied: copied, problem: copied.failed.first);
    }
    final problem = await _write([
      {
        'path': ['host', 'history', 'stores', provider],
        'value': {'provider': provider, if (settings.isNotEmpty) 'settings': settings},
      },
      {'path': ['host', 'history', 'store'], 'value': provider},
    ]);
    return (copied: copied, problem: problem);
  }

  /// Brings every session of the place [name] into the primary store.
  Future<HistoryCopy> bringIn(String name) async => HistoryCopy.read(await _call('history/copy', {'from': name, 'to': _primary}));

  /// Copies the sessions [ids] of the primary store to the place [name].
  Future<HistoryCopy> copyTo(String name, List<String> ids) async {
    final copied = HistoryCopy.read(await _call('history/copy', {'from': _primary, 'to': name, 'sessions': ids}));
    await load();
    return copied;
  }

  /// Removes the sessions [ids] and everything recorded of them from the primary store.
  Future<int> delete(List<String> ids) async {
    final answer = _map(await _call('history/delete', {'sessions': ids}));
    await load();
    return (answer['deleted'] as List<Object?>? ?? const []).length;
  }

  /// A page of the primary store's sessions, newest first, narrowed to those whose title holds [text].
  Future<List<RecordedSession>> sessions({String? text, int limit = 50}) async {
    final answer = _map(await _call('history/sessions', {'limit': limit, if (text != null && text.isNotEmpty) 'text': text}));
    return [
      for (final each in answer['sessions'] as List<Object?>? ?? const [])
        if (each is Map<Object?, Object?>) RecordedSession.read(each),
    ];
  }

  /// Has the host start again, so what was written takes hold.
  Future<void> restartHost() async {
    if (restart == null || !await restart!()) return;
    _restartPending = false;
    notifyListeners();
    unawaited(load());
  }
}

const _mib = 1 << 20;
const _kib = 1 << 10;

/// A size in bytes as a person reads it.
String historySize(int bytes) {
  const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB'];
  var size = bytes.toDouble(), unit = 0;
  while (size >= 1024 && unit < units.length - 1) {
    size /= 1024;
    unit++;
  }
  return unit == 0 ? '$bytes B' : '${size.toStringAsFixed(size >= 10 ? 0 : 1)} ${units[unit]}';
}

/// Settings, History: where sessions are kept, whether they are recorded, the other places they are found, and copying and deleting.
class HistorySection extends StatefulWidget {
  const HistorySection({super.key, required this.settings});

  final HistorySettings settings;

  @override
  State<HistorySection> createState() => _HistorySectionState();
}

class _HistorySectionState extends State<HistorySection> {
  String? _note;
  final _filter = TextEditingController();
  List<RecordedSession>? _sessions;
  final _chosen = <String>{};
  String? _copyTo;

  @override
  void initState() {
    super.initState();
    if (!widget.settings.loaded && !widget.settings.loading) unawaited(widget.settings.load());
    unawaited(_listSessions());
  }

  @override
  void dispose() {
    _filter.dispose();
    super.dispose();
  }

  void _say(String? problem) {
    if (problem != null && mounted) setState(() => _note = problem);
  }

  void _snack(String message, {NoticeKind kind = NoticeKind.info}) => ShellNotices.maybeOf(context)?.show(message, kind: kind);

  Future<void> _listSessions() async {
    try {
      final found = await widget.settings.sessions(text: _filter.text.trim());
      if (!mounted) return;
      setState(() {
        _sessions = found;
        _chosen.removeWhere((id) => !found.any((each) => each.id == id));
      });
    } on Object catch (error) {
      if (mounted) setState(() => _note = HistorySettings._failure(error));
    }
  }

  String _copyWords(AppText text, HistoryCopy copied) =>
      text('history.copied', {'imported': copied.imported, 'skipped': copied.skipped, 'failed': copied.failed.length});

  Future<void> _change() async {
    final settings = widget.settings;
    final made = await showDialog<_NewPlace>(context: context, builder: (_) => _ChangePlaceDialog(settings: settings));
    if (made == null || !mounted) return;
    final text = AppText.of(context);
    final done = await settings.usePlace(made.provider, made.settings, move: made.move);
    if (!mounted) return;
    if (done.copied case final copied?) _snack(_copyWords(text, copied));
    _say(done.problem);
  }

  Future<void> _testPlace(HistoryPlace place) async {
    final found = await widget.settings.testPlace(place.name);
    if (!mounted) return;
    final text = AppText.of(context);
    _snack(
      found.ok ? text('history.test_ok', {'name': place.name, 'millis': found.millis}) : text('history.test_failed', {'name': place.name, 'why': found.why ?? ''}),
      kind: found.ok ? NoticeKind.info : NoticeKind.error,
    );
  }

  Future<void> _bringIn(HistoryPlace place) async {
    try {
      final copied = await widget.settings.bringIn(place.name);
      if (!mounted) return;
      _snack(_copyWords(AppText.of(context), copied));
      await widget.settings.load();
      await _listSessions();
    } on Object catch (error) {
      _say(HistorySettings._failure(error));
    }
  }

  Future<void> _copySelected() async {
    final target = _copyTo;
    if (target == null || _chosen.isEmpty) return;
    try {
      final copied = await widget.settings.copyTo(target, [..._chosen]);
      if (mounted) _snack(_copyWords(AppText.of(context), copied));
    } on Object catch (error) {
      _say(HistorySettings._failure(error));
    }
  }

  Future<void> _deleteSelected() async {
    final text = AppText.of(context);
    final count = _chosen.length;
    final sure = await showDialog<bool>(
      context: context,
      builder: (dialog) => AlertDialog(
        title: Text(text('history.delete_title', {'count': count})),
        content: Text(text('history.delete_body')),
        actions: [
          TextButton(key: const Key('history-delete-cancel'), onPressed: () => Navigator.pop(dialog, false), child: Text(text('common.cancel'))),
          FilledButton(key: const Key('history-delete-confirm'), onPressed: () => Navigator.pop(dialog, true), child: Text(text('history.delete'))),
        ],
      ),
    );
    if (sure != true || !mounted) return;
    try {
      final gone = await widget.settings.delete([..._chosen]);
      if (!mounted) return;
      _chosen.clear();
      _snack(text('history.deleted', {'count': gone}));
      await _listSessions();
    } on Object catch (error) {
      _say(HistorySettings._failure(error));
    }
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.settings,
    builder: (context, _) {
      final s = widget.settings;
      final scheme = Theme.of(context).colorScheme;
      final theme = Theme.of(context).textTheme;
      final text = AppText.of(context);
      final primary = s.primary;
      return Column(key: const Key('history-section'), crossAxisAlignment: CrossAxisAlignment.start, children: [
        Text(text('history.intro'), style: theme.bodyMedium?.copyWith(color: scheme.onSurfaceVariant)),
        const SizedBox(height: 12),
        if (s.problem case final problem?)
          Padding(padding: const EdgeInsets.only(bottom: 12), child: Text(problem, key: const Key('history-problem'), style: TextStyle(color: scheme.error))),
        if (s.loading && !s.loaded) const Padding(padding: EdgeInsets.all(12), child: LinearProgressIndicator()),
        if (s.loaded) ...[
          SettingsGroup(
            key: const Key('history-kept'),
            title: text('history.kept'),
            trailing: FilledButton.tonal(key: const Key('history-change'), onPressed: s.choosable.isEmpty || !s.writable ? null : () => unawaited(_change()), child: Text(text('history.change'))),
            children: [
              SettingsRow(
                key: const Key('history-primary'),
                title: primary == null ? s.primaryName : primary.title,
                description: [
                  if (primary != null && primary.location.isNotEmpty) primary.location,
                  if (primary != null && primary.sessions != null)
                    text('history.count', {'count': primary.sessions!, 'size': historySize(primary.bytes ?? 0)}),
                  ?primary?.why,
                ].join('\n'),
              ),
              if (s.notice case final notice?)
                Padding(padding: const EdgeInsets.fromLTRB(16, 0, 16, 8), child: Text(notice, key: const Key('history-notice'), style: TextStyle(color: scheme.error))),
            ],
          ),
          SettingsGroup(
            key: const Key('history-recording'),
            title: text('history.recording'),
            children: [
              SwitchRow(
                title: text('history.record'),
                description: text('history.record_help'),
                value: s.recording,
                enabled: s.writable,
                onChanged: (on) => unawaited(s.setRecording(on: on).then(_say)),
              ),
              for (final (key, title, value, unit, presets, scale) in [
                ('max_session_bytes', text('history.max_session_bytes'), s.maxSessionBytes ~/ _mib, 'MiB', <num>[1, 16, 64, 256], _mib),
                ('max_total_bytes', text('history.max_total_bytes'), s.maxTotalBytes ~/ _mib, 'MiB', <num>[256, 1024, 4096, 16384], _mib),
                ('max_sessions', text('history.max_sessions'), s.maxSessions, '', <num>[100, 1000, 10000], 1),
                ('attachment_bytes', text('history.attachment_bytes'), s.attachmentBytes ~/ _kib, 'KiB', <num>[16, 64, 256, 1024], _kib),
              ])
                NumberRow(
                  title: title,
                  child: true,
                  fieldKey: ValueKey('history-limit-$key'),
                  unit: unit.isEmpty ? null : unit,
                  value: value,
                  presets: presets,
                  onChanged: (n) => unawaited(s.setLimit(key, n.toInt() * scale).then(_say)),
                ),
            ],
          ),
          if (s.others.isNotEmpty)
            SettingsGroup(
              key: const Key('history-others'),
              title: text('history.others'),
              children: [
                for (final place in s.others)
                  SettingsRow(
                    key: Key('history-place-${place.name}'),
                    title: {place.name, place.title}.join(' / '),
                    description: [
                      if (place.location.isNotEmpty) place.location,
                      if (place.open && place.sessions != null) text('history.count', {'count': place.sessions!, 'size': historySize(place.bytes ?? 0)}),
                      if (!place.open) text('history.unavailable', {'why': place.why ?? ''}),
                    ].join('\n'),
                    control: Row(mainAxisSize: MainAxisSize.min, children: [
                      TextButton(key: Key('history-test-${place.name}'), onPressed: () => unawaited(_testPlace(place)), child: Text(text('history.test'))),
                      TextButton(key: Key('history-bring-${place.name}'), onPressed: place.open && s.writable ? () => unawaited(_bringIn(place)) : null, child: Text(text('history.bring_in'))),
                    ]),
                  ),
              ],
            ),
          SettingsGroup(
            key: const Key('history-sessions'),
            title: text('history.sessions'),
            children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 4, 16, 4),
                child: TextField(
                  key: const Key('history-filter'),
                  controller: _filter,
                  decoration: InputDecoration(isDense: true, labelText: text('history.filter'), border: const OutlineInputBorder()),
                  onSubmitted: (_) => unawaited(_listSessions()),
                ),
              ),
              if (_sessions case final found?) ...[
                if (found.isEmpty) Padding(padding: const EdgeInsets.all(16), child: Text(text('history.no_sessions'), key: const Key('history-none'))),
                for (final each in found)
                  CheckboxListTile(
                    key: Key('history-session-${each.id}'),
                    dense: true,
                    controlAffinity: ListTileControlAffinity.leading,
                    value: _chosen.contains(each.id),
                    onChanged: (on) => setState(() => on == true ? _chosen.add(each.id) : _chosen.remove(each.id)),
                    title: Text(each.title.isEmpty ? each.id : each.title, maxLines: 1, overflow: TextOverflow.ellipsis),
                    subtitle: Text([each.harness, each.cwd, historySize(each.bytes)].where((part) => part.isNotEmpty).join('  '), maxLines: 1, overflow: TextOverflow.ellipsis),
                  ),
              ],
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 8, 16, 8),
                child: Wrap(spacing: 8, runSpacing: 8, crossAxisAlignment: WrapCrossAlignment.center, children: [
                  DropdownButton<String>(
                    key: const Key('history-copy-to'),
                    hint: Text(text('history.copy_to')),
                    value: _copyTo,
                    items: [
                      for (final place in s.others)
                        if (place.writable) DropdownMenuItem(value: place.name, child: Text(place.name)),
                    ],
                    onChanged: (name) => setState(() => _copyTo = name),
                  ),
                  FilledButton.tonal(key: const Key('history-copy'), onPressed: _chosen.isEmpty || _copyTo == null ? null : () => unawaited(_copySelected()), child: Text(text('history.copy'))),
                  OutlinedButton(key: const Key('history-delete'), onPressed: _chosen.isEmpty || !s.writable ? null : () => unawaited(_deleteSelected()), child: Text(text('history.delete'))),
                ]),
              ),
            ],
          ),
          if (_note case final note?) Padding(padding: const EdgeInsets.only(top: 8), child: Text(note, key: const Key('history-note'), style: TextStyle(color: scheme.error))),
          if (s.restartPending)
            Card(
              key: const Key('history-restart-note'),
              child: Padding(
                padding: const EdgeInsets.all(12),
                child: Row(children: [
                  Expanded(child: Text(text('history.restart_note'))),
                  if (s.restart != null) FilledButton(key: const Key('history-restart'), onPressed: () => unawaited(s.restartHost()), child: Text(text('history.restart'))),
                ]),
              ),
            ),
        ],
      ]);
    },
  );
}

/// The place a person chose to keep sessions in, with its settings, and whether the sessions kept now go there.
final class _NewPlace {
  const _NewPlace(this.provider, this.settings, {required this.move});

  final String provider;
  final Map<String, Object?> settings;
  final bool move;
}

class _ChangePlaceDialog extends StatefulWidget {
  const _ChangePlaceDialog({required this.settings});

  final HistorySettings settings;

  @override
  State<_ChangePlaceDialog> createState() => _ChangePlaceDialogState();
}

class _ChangePlaceDialogState extends State<_ChangePlaceDialog> {
  late HistoryProvider _provider = widget.settings.choosable.firstWhere(
    (each) => each.id == widget.settings.primary?.provider,
    orElse: () => widget.settings.choosable.first,
  );
  Map<String, Object?> _values = const {};
  bool _move = true, _testing = false;
  String? _problem;
  HistoryTest? _tested;

  Map<String, Object?> get _collected => collectSchemaValues(_provider.schema, _provider.form, _values);

  Future<void> _test() async {
    final problem = schemaProblem(_provider.schema, _provider.form, _values);
    if (problem != null) {
      setState(() => _problem = problem);
      return;
    }
    setState(() {
      _testing = true;
      _problem = null;
    });
    final found = await widget.settings.test(_provider.id, _collected);
    if (mounted) {
      setState(() {
        _testing = false;
        _tested = found;
      });
    }
  }

  void _use() {
    final problem = schemaProblem(_provider.schema, _provider.form, _values);
    if (problem != null) {
      setState(() => _problem = problem);
      return;
    }
    Navigator.pop(context, _NewPlace(_provider.id, _collected, move: _move));
  }

  @override
  Widget build(BuildContext context) {
    final text = AppText.of(context);
    final scheme = Theme.of(context).colorScheme;
    final tested = _tested;
    return AlertDialog(
      title: Text(text('history.change')),
      content: SizedBox(
        width: 440,
        child: SingleChildScrollView(
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            DropdownButtonFormField<HistoryProvider>(
              key: const Key('history-new-provider'),
              initialValue: _provider,
              decoration: InputDecoration(labelText: text('history.provider')),
              items: [for (final provider in widget.settings.choosable) DropdownMenuItem(value: provider, child: Text(provider.title))],
              onChanged: (provider) => setState(() {
                _provider = provider ?? _provider;
                _values = const {};
                _tested = null;
              }),
            ),
            Padding(padding: const EdgeInsets.only(top: 8), child: Text(_provider.location, key: const Key('history-new-location'))),
            const SizedBox(height: 8),
            SchemaFields(key: ValueKey(_provider.id), schema: _provider.schema, form: _provider.form, values: _values, idPrefix: 'history-new', onValues: (held) => _values = held),
            CheckboxListTile(
              key: const Key('history-new-move'),
              contentPadding: EdgeInsets.zero,
              controlAffinity: ListTileControlAffinity.leading,
              value: _move,
              onChanged: (on) => setState(() => _move = on ?? false),
              title: Text(text('history.move')),
            ),
            if (_problem case final problem?) Text(problem, key: const Key('history-new-problem'), style: TextStyle(color: scheme.error)),
            if (tested != null)
              Text(
                tested.ok ? text('history.tried', {'millis': tested.millis}) : text('history.tried_failed', {'why': tested.why ?? ''}),
                key: const Key('history-new-tested'),
                style: TextStyle(color: tested.ok ? null : scheme.error),
              ),
          ]),
        ),
      ),
      actions: [
        TextButton(key: const Key('history-new-cancel'), onPressed: () => Navigator.pop(context), child: Text(text('common.cancel'))),
        OutlinedButton(key: const Key('history-new-test'), onPressed: _testing ? null : () => unawaited(_test()), child: Text(text('history.test'))),
        FilledButton(key: const Key('history-new-use'), onPressed: _use, child: Text(text('history.use'))),
      ],
    );
  }
}
