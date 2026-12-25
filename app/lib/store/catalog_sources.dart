import 'dart:async';

import 'package:caney/shell.dart' show NoticeKind, ShellDialog, ShellNotices;
import 'package:material_ui/material_ui.dart';

import '../config/catalog_specs.dart';
import '../desktop/control_client.dart' show ControlFailed;
import '../forms/form_dialog.dart';
import '../forms/shared_form.dart';
import '../selectable.dart';
import '../l10n/app_text.dart';
import '../settings/off_switch.dart';
import '../settings/settings_row.dart';
import '../shell/confirm_remove.dart';
import 'catalog_types.dart';
import 'overlay_page.dart' show oneLine;
import 'source_uri.dart';

/// What the app asks the host with: `store/catalogs` and `store/catalog_set`.
typedef CatalogCall = Future<Object?> Function(String method, Map<String, Object?> params);

/// The catalogs of every Store type, as the host merges them: what each type's extension registers, then canoa.cfg's entries by label.
/// A default can be turned off and on, replaced by an entry of the same label, or left; an entry can be added or taken out. Every
/// change is one call to the host, which writes canoa.cfg and answers with the rows it now has.
class CatalogSources extends ChangeNotifier {
  CatalogSources(this._call);

  final CatalogCall _call;

  bool _disposed = false;
  List<CatalogType> _types = const [];
  String? _problem;
  bool _loading = false, _loaded = false;
  final _busy = <String>{};

  List<CatalogType> get types => _types;
  String? get problem => _problem;
  bool get loading => _loading;
  bool get loaded => _loaded;

  /// Whether a change of the catalog [label] of the type [type] is being made.
  bool busy(String type, String label) => _busy.contains('$type/$label');

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }

  @override
  void notifyListeners() {
    if (!_disposed) super.notifyListeners();
  }

  /// Reads the types and what the host last read of each catalog; nothing is fetched to show them.
  Future<void> load() async {
    _loading = true;
    notifyListeners();
    try {
      _types = catalogTypesFromAnswer(await _call('store/catalogs', const {}));
      _problem = null;
      _loaded = true;
    } on ControlFailed catch (error) {
      _problem = error.message;
    } on Object catch (error) {
      _problem = '$error';
    } finally {
      _loading = false;
      notifyListeners();
    }
  }

  /// The place [uri] names with its revision fixed, as the host's provider of the scheme says it (`content/resolve`). Throws
  /// [ControlFailed] with the host's words.
  Future<String> resolveUri(String uri) async {
    final answer = await _call('content/resolve', {'uri': uri});
    if (answer is Map && answer['uri'] is String && (answer['uri'] as String).isNotEmpty) return answer['uri']! as String;
    throw ControlFailed(-32602, 'the host gave no fixed address');
  }

  /// The ref each source followed before it was pinned, by `type/label`, so following it again goes back to the same branch or tag.
  final _followed = <String, String>{};

  /// Pins the catalog [label] of [type], whose source is [spec]'s, to the commit its ref names now: canoa.cfg then holds the source
  /// with `?ref=<commit>`. Returns what is wrong, or null.
  Future<String?> pin(String type, String label, CatalogSpec spec) async {
    final source = spec.source ?? (spec.fields['source'] is String ? spec.fields['source']! as String : null);
    if (source == null) return null;
    try {
      final fixed = await resolveUri(source);
      final before = refOf(source);
      if (before != null && !isCommitId(before)) _followed['$type/$label'] = before;
      return await set(type, label, _with(spec, fixed).toRaw());
    } on ControlFailed catch (error) {
      return error.message;
    } on Object catch (error) {
      return '$error';
    }
  }

  /// Undoes [pin]: the source follows its branch or tag again, the one it followed before when this session knows it, else the
  /// repository's default branch.
  Future<String?> follow(String type, String label, CatalogSpec spec) async {
    final source = spec.source ?? (spec.fields['source'] is String ? spec.fields['source']! as String : null);
    if (source == null) return null;
    return set(type, label, _with(spec, withRef(source, _followed.remove('$type/$label'))).toRaw());
  }

  /// [spec] reading [source] in place of what it read.
  static CatalogSpec _with(CatalogSpec spec, String source) {
    final fields = {...spec.fields, 'source': source};
    return CatalogSpec(spec.generator, fields);
  }

  /// Makes the catalog [label] of [type] what [entry] says: `false` turns it off, a string or a table replaces or adds it, and null
  /// takes the entry out of canoa.cfg. Returns what is wrong in the host's words, or null once canoa.cfg holds it.
  Future<String?> set(String type, String label, Object? entry) async {
    final key = '$type/$label';
    if (!_busy.add(key)) return null;
    notifyListeners();
    try {
      await _call('store/catalog_set', {'type': type, 'label': label, 'entry': entry});
      await load();
      return null;
    } on ControlFailed catch (error) {
      return error.message;
    } on Object catch (error) {
      return '$error';
    } finally {
      _busy.remove(key);
      notifyListeners();
    }
  }
}

/// The word and the mark of a catalog whose answer is fixed to a revision.
class TrustBadge extends StatelessWidget {
  const TrustBadge({super.key, required this.trust});

  /// `pinned`.
  final String trust;

  @override
  Widget build(BuildContext context) {
    final color = Theme.of(context).colorScheme.tertiary;
    return Tooltip(
      message: context.t('catalogs.trust.$trust.help'),
      child: Row(mainAxisSize: MainAxisSize.min, children: [
        Icon(Icons.push_pin_outlined, size: 14, color: color),
        const SizedBox(width: 2),
        Text(context.t('catalogs.trust.$trust'), style: Theme.of(context).textTheme.labelSmall?.copyWith(color: color)),
      ]),
    );
  }
}

/// Settings, Catalog sources: each Store type's catalogs with where each comes from, whether it is pinned and when it was read.
class CatalogSourcesSection extends StatefulWidget {
  const CatalogSourcesSection({super.key, required this.sources});

  final CatalogSources sources;

  @override
  State<CatalogSourcesSection> createState() => _CatalogSourcesSectionState();
}

class _CatalogSourcesSectionState extends State<CatalogSourcesSection> {
  @override
  void initState() {
    super.initState();
    if (!widget.sources.loaded && !widget.sources.loading) unawaited(widget.sources.load());
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.sources,
    builder: (context, _) {
      final s = widget.sources;
      final scheme = Theme.of(context).colorScheme;
      return Column(key: const Key('catalog-sources-section'), crossAxisAlignment: CrossAxisAlignment.start, children: [
        Text(context.t('catalogs.intro'), style: Theme.of(context).textTheme.bodyMedium?.copyWith(color: scheme.onSurfaceVariant)),
        const SizedBox(height: 12),
        if (s.problem case final problem?)
          Padding(
            padding: const EdgeInsets.only(bottom: 12),
            child: Text(oneLine(problem), key: const Key('catalog-sources-problem'), style: TextStyle(color: scheme.error)),
          ),
        if (s.loading && !s.loaded) const Padding(padding: EdgeInsets.all(12), child: LinearProgressIndicator()),
        for (final type in s.types)
          SettingsGroup(
            key: Key('catalog-type-${type.id}'),
            title: '${type.title} · ${type.words.plural}',
            trailing: TextButton.icon(
              key: Key('catalog-add-${type.id}'),
              onPressed: () => unawaited(_edit(context, type, null)),
              icon: const Icon(Icons.add, size: 18),
              label: Text(context.t('catalogs.add', {'noun': type.words.noun})),
            ),
            children: [
              if (type.rows.isEmpty) Padding(padding: const EdgeInsets.all(12), child: Text(context.t('catalogs.none', {'plural': type.words.plural}))),
              for (final row in type.rows) _CatalogSourceTile(key: Key('catalog-source-${type.id}-${row.label}'), sources: s, type: type, row: row, onEdit: () => unawaited(_edit(context, type, row))),
            ],
          ),
      ]);
    },
  );

  Future<void> _edit(BuildContext context, CatalogType type, CatalogRow? row) => showFormDialog<void>(
    context,
    builder: (dialog, guard) => Selectable(child: CatalogEntryDialog(sources: widget.sources, type: type, replacing: row, guard: guard)),
  );
}

/// One catalog: its label, where it comes from and whether it is pinned on the first line; where it reads from, what pins it and when
/// it was read below; and what can be done with it at the right.
class _CatalogSourceTile extends StatelessWidget {
  const _CatalogSourceTile({super.key, required this.sources, required this.type, required this.row, required this.onEdit});

  final CatalogSources sources;
  final CatalogType type;
  final CatalogRow row;
  final VoidCallback onEdit;

  Future<void> _turn(BuildContext context, bool on) async {
    final problem = await sources.set(type.id, row.label, on ? null : false);
    if (problem != null && context.mounted) ShellNotices.maybeOf(context)?.show(problem, kind: NoticeKind.error);
  }

  Future<void> _remove(BuildContext context) async {
    if (!await confirmRemoval(
      context,
      title: context.t('catalogs.remove_title', {'label': row.label}),
      body: context.t(row.origin == 'replaced' ? 'catalogs.remove_replaced' : 'catalogs.remove_added'),
      confirmLabel: context.t(row.origin == 'replaced' ? 'catalogs.restore' : 'catalogs.remove'),
      cancelLabel: context.t('common.cancel'),
      dialogKey: Key('catalog-remove-dialog-${row.label}'),
      cancelKey: null,
      confirmKey: Key('catalog-remove-confirm-${row.label}'),
    ) || !context.mounted) {
      return;
    }
    final problem = await sources.set(type.id, row.label, null);
    if (problem != null && context.mounted) ShellNotices.maybeOf(context)?.show(problem, kind: NoticeKind.error);
  }

  /// The source of a catalog that can be pinned or let follow its branch again: one the person may change that reads a place.
  String? _pinning(CatalogRow row) => row.fixed || !row.enabled || row.spec == null ? null : row.spec!.source;

  Future<void> _pin(BuildContext context, {required bool follow}) async {
    final spec = row.spec!;
    final problem = follow ? await sources.follow(type.id, row.label, spec) : await sources.pin(type.id, row.label, spec);
    if (problem != null && context.mounted) ShellNotices.maybeOf(context)?.show(problem, kind: NoticeKind.error);
  }

  String _read(BuildContext context) {
    if (row.from == 'snapshot') return context.t('catalogs.read.snapshot');
    final at = row.fetched;
    if (row.from == null || at == null) return '';
    final time = DateTime.fromMillisecondsSinceEpoch(at);
    String two(int n) => n.toString().padLeft(2, '0');
    return context.t('catalogs.read.at', {'when': '${time.year}-${two(time.month)}-${two(time.day)} ${two(time.hour)}:${two(time.minute)}'});
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final busy = sources.busy(type.id, row.label);
    final lines = [
      if (row.problem != null) row.problem!,
      if (row.problem == null) row.shown,
      if (row.pin != null) context.t('catalogs.pinned_at', {'pin': row.pin}),
      if (row.ttl != null) context.t('catalogs.ttl', {'seconds': row.ttl}),
      if (row.layer != null) context.t(row.inherited ? 'catalogs.layer' : 'catalogs.layer_replaced', {'layer': row.layer}),
      _read(context),
    ].where((line) => line.isNotEmpty).map(oneLine).join('\n');
    return SettingsRow(
      title: row.label,
      description: lines,
      control: Row(mainAxisSize: MainAxisSize.min, children: [
        _Chip(key: Key('catalog-origin-${type.id}-${row.label}'), text: context.t('catalogs.origin.${row.origin}')),
        if (row.trust != null && row.enabled) ...[const SizedBox(width: 8), TrustBadge(key: Key('catalog-trust-${type.id}-${row.label}'), trust: row.trust!)],
        if (!row.enabled) ...[const SizedBox(width: 8), OffBadge(reason: context.t('catalogs.off_reason', {'label': row.label}))],
        const SizedBox(width: 4),
        if (_pinning(row) case final source?)
          if (isPinnedUri(source))
            IconButton(
              key: Key('catalog-follow-${type.id}-${row.label}'),
              tooltip: context.t('catalogs.follow_branch'),
              icon: const Icon(Icons.push_pin),
              onPressed: busy ? null : () => unawaited(_pin(context, follow: true)),
            )
          else if (type.resolves(source))
            IconButton(
              key: Key('catalog-pin-${type.id}-${row.label}'),
              tooltip: context.t('catalogs.pin_to_commit'),
              icon: const Icon(Icons.push_pin_outlined),
              onPressed: busy ? null : () => unawaited(_pin(context, follow: false)),
            ),
        if (!row.fixed && (row.origin != 'added' || row.inherited))
          IconButton(
            key: Key('catalog-replace-${type.id}-${row.label}'),
            tooltip: context.t('catalogs.replace'),
            icon: const Icon(Icons.edit_outlined),
            onPressed: busy ? null : onEdit,
          ),
        if ((row.origin == 'default' || row.inherited) && !row.fixed)
          OffSwitch(
            key: Key('catalog-switch-${type.id}-${row.label}'),
            on: row.enabled,
            label: context.t('switch.turn', {'name': row.label}),
            onChanged: busy ? null : (on) => unawaited(_turn(context, on)),
          )
        else if (!row.fixed)
          IconButton(
            key: Key('catalog-remove-${type.id}-${row.label}'),
            tooltip: context.t(row.origin == 'replaced' ? 'catalogs.restore' : 'catalogs.remove'),
            icon: Icon(row.origin == 'replaced' ? Icons.restore : Icons.delete_outline, color: scheme.onSurfaceVariant),
            onPressed: busy ? null : () => unawaited(_remove(context)),
          ),
      ]),
    );
  }
}

class _Chip extends StatelessWidget {
  const _Chip({super.key, required this.text});

  final String text;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return DecoratedBox(
      decoration: BoxDecoration(border: Border.all(color: scheme.outlineVariant), borderRadius: BorderRadius.circular(6)),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1),
        child: Text(text, style: Theme.of(context).textTheme.labelSmall?.copyWith(color: scheme.onSurfaceVariant)),
      ),
    );
  }
}

/// The dialog that replaces a default (the label is its own) or adds a catalog: the label, the source that reads it among those that
/// serve the type and that source's own form, and what pins it.
class CatalogEntryDialog extends StatefulWidget {
  const CatalogEntryDialog({super.key, required this.sources, required this.type, this.replacing, this.guard});

  final CatalogSources sources;
  final CatalogType type;

  /// The catalog this one replaces; null to add one.
  final CatalogRow? replacing;

  /// Told whether something was written or chosen, and whether the catalog is being saved.
  final DialogGuard? guard;

  @override
  State<CatalogEntryDialog> createState() => _CatalogEntryDialogState();
}

class _CatalogEntryDialogState extends State<CatalogEntryDialog> {
  late final _label = TextEditingController(text: widget.replacing?.label ?? '');
  final _pin = TextEditingController();
  /// What each source's form holds, by the source's id; a catalog being replaced starts with what it was read with.
  late final _held = <String, Map<String, Object?>>{
    if (widget.replacing?.spec case final spec?) _idOfSpec(spec): {...spec.fields},
  };
  late String? _chosen = widget.replacing?.spec == null ? null : _idOfSpec(widget.replacing!.spec!);

  /// The controller of each source's form, by the source's id, so that going back to one finds what was typed in it.
  final _forms = <String, SharedFormController>{};
  SharedFormController get _controller => _forms.putIfAbsent(_idOf(_form), SharedFormController.new);

  /// What tells a generator from the document form.
  static String _idOf(CatalogSourceForm form) => form.generator ? 'generator:${form.id}' : form.id;
  static String _idOfSpec(CatalogSpec spec) => spec.generator != null ? 'generator:${spec.generator}' : CatalogSourceForm.document.id;
  String? _problem;
  var _saving = false;
  var _generation = 0;
  var _resolving = false;

  /// The form of a source was changed, or another source chosen.
  var _touched = false;

  @override
  void initState() {
    super.initState();
    widget.guard
      ?..dirty = (() => _touched || _pin.text.trim().isNotEmpty || (widget.replacing == null && _label.text.trim().isNotEmpty))
      ..busy = (() => _saving || _resolving);
  }

  /// The source the form holds, written as the full URI, or null when it holds none.
  String? get _source {
    final typed = _held[_idOf(_form)]?['source'];
    return typed is String && typed.trim().isNotEmpty ? sourceUri(typed, type: widget.type.id) : null;
  }

  /// Writes [source] into the source field and draws it again.
  void _write(String source) => setState(() {
    _held.putIfAbsent(_idOf(_form), () => {})['source'] = source;
    _generation++;
    _problem = null;
  });

  Future<void> _pinSource() async {
    final source = _source;
    if (source == null) return;
    setState(() => _resolving = true);
    try {
      final fixed = await widget.sources.resolveUri(source);
      if (!mounted) return;
      final before = refOf(source);
      if (before != null && !isCommitId(before)) _before[fixed] = before;
      _write(fixed);
    } on ControlFailed catch (error) {
      if (mounted) setState(() => _problem = error.message);
    } finally {
      if (mounted) setState(() => _resolving = false);
    }
  }

  /// The ref a source followed before it was pinned here, by the pinned source.
  final _before = <String, String>{};

  void _followSource() {
    final source = _source;
    if (source == null) return;
    _write(withRef(source, _before.remove(source)));
  }

  @override
  void dispose() {
    _label.dispose();
    _pin.dispose();
    for (final controller in _forms.values) {
      controller.dispose();
    }
    super.dispose();
  }

  List<CatalogSourceForm> get _offered => widget.type.forms;
  CatalogSourceForm get _form => _offered.where((each) => _idOf(each) == _chosen).firstOrNull ?? _offered.first;

  Future<void> _save() async {
    final form = _form;
    final label = _label.text.trim();
    if (label.isEmpty) {
      setState(() => _problem = context.t('catalogs.label_needed'));
      return;
    }
    if (!_controller.check()) {
      setState(() => _problem = context.t('form.fix'));
      return;
    }
    final kept = _controller.values();
    // What was typed is written as the full URI.
    if (kept['source'] case final String typed) {
      final uri = kept['source'] = sourceUri(typed, type: widget.type.id);
      final why = widget.type.schemeProblem(uri);
      if (why != null) {
        setState(() => _problem = context.t(why, {'scheme': schemeOf(uri) ?? '', 'type': widget.type.title, 'schemes': widget.type.schemes.map((each) => each.scheme).join(', ')}));
        return;
      }
    }
    final pin = _pin.text.trim();
    final document = !form.generator;
    final bare = document && pin.isEmpty && kept.length == 1 && kept['source'] is String;
    final entry = bare
        ? kept['source']
        : <String, Object?>{if (form.generator) 'generator': form.id, ...kept, if (pin.isNotEmpty) 'pin': pin};
    setState(() {
      _saving = true;
      _problem = null;
    });
    final why = await widget.sources.set(widget.type.id, label, entry);
    if (!mounted) return;
    if (why == null) {
      Navigator.pop(context);
    } else {
      setState(() {
        _saving = false;
        _problem = why;
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final form = _form;
    final replacing = widget.replacing;
    return ShellDialog(
      key: const Key('catalog-entry-dialog'),
      title: replacing == null ? context.t('catalogs.add_title', {'type': widget.type.title}) : context.t('catalogs.replace_title', {'label': replacing.label}),
      body: Padding(
          // Room for the label over the first box, which the scroll would cut.
          padding: const EdgeInsets.only(top: 8),
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
            TextField(
              key: const Key('catalog-entry-label'),
              controller: _label,
              readOnly: replacing != null,
              decoration: InputDecoration(labelText: context.t('catalogs.label')),
            ),
            if (_offered.length > 1)
              DropdownButton<String>(
                key: const Key('catalog-entry-provider'),
                isExpanded: true,
                value: _idOf(form),
                items: [for (final each in _offered) DropdownMenuItem(value: _idOf(each), child: Text(each.extension == null ? each.title : '${each.title} (${each.extension})'))],
                onChanged: (id) => setState(() {
                  _chosen = id;
                  _touched = true;
                  _problem = null;
                }),
              ),
            if (form.help case final help?) Padding(padding: const EdgeInsets.only(top: 4), child: Text(help)),
            SharedForm(
              key: ValueKey('${_idOf(form)}/$_generation'),
              controller: _controller,
              schema: form.schema,
              form: form.form,
              values: _held[_idOf(form)] ?? const {},
              unsetChoice: true,
              onChanged: (values) => setState(() {
                _held[_idOf(form)] = values;
                _touched = true;
              }),
              onSubmitted: (_) => unawaited(_save()),
            ),
            if (_source case final source?)
              if (isPinnedUri(source))
                Align(
                  alignment: AlignmentDirectional.centerStart,
                  child: TextButton.icon(
                    key: const Key('catalog-entry-follow'),
                    icon: const Icon(Icons.push_pin),
                    label: Text(context.t('catalogs.follow_branch')),
                    onPressed: _followSource,
                  ),
                )
              else if (widget.type.resolves(source))
                Align(
                  alignment: AlignmentDirectional.centerStart,
                  child: TextButton.icon(
                    key: const Key('catalog-entry-pin-commit'),
                    icon: const Icon(Icons.push_pin_outlined),
                    label: Text(context.t('catalogs.pin_to_commit')),
                    onPressed: _resolving ? null : () => unawaited(_pinSource()),
                  ),
                ),
            TextField(
              key: const Key('catalog-entry-pin'),
              controller: _pin,
              decoration: InputDecoration(labelText: context.t('catalogs.pin'), helperText: context.t('catalogs.pin_help')),
            ),
            if (_problem case final problem?)
              Padding(
                padding: const EdgeInsets.only(top: 8),
                child: Text(oneLine(problem), key: const Key('catalog-entry-problem'), style: TextStyle(color: Theme.of(context).colorScheme.error)),
              ),
          ]),
        ),
      actions: [
        TextButton(onPressed: _saving ? null : () => Navigator.pop(context), child: Text(context.t('common.cancel'))),
        FilledButton(key: const Key('catalog-entry-save'), onPressed: _saving ? null : () => unawaited(_save()), child: Text(context.t('common.save'))),
      ],
    );
  }
}
