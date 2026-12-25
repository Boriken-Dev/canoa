import 'dart:async';

import 'package:caney/shell.dart' show NoticeKind, ShellNotices;
import 'package:material_ui/material_ui.dart';

import '../desktop/control_client.dart' show ControlFailed;
import '../forms/shared_form.dart';
import '../l10n/app_text.dart';
import '../shell/confirm_remove.dart';
import 'host_sections.dart';
import 'local_file.dart';
import 'settings_row.dart';

/// One input a kind of row takes beside its form: a file of this device, or something confidential. It is drawn in place in the row's
/// form and handed to the host apart from the form's values.
final class KindInput {
  const KindInput({required this.id, required this.title, required this.isFile, this.detail, this.required = false});

  final String id, title;
  final String? detail;

  /// A file of this device (its bytes go as base64); otherwise confidential text typed with no echo.
  final bool isFile;
  final bool required;

  static KindInput? parse(Object? json) {
    if (json is! Map) return null;
    final id = json['id'], title = json['title'], control = json['control'];
    if (id is! String || id.isEmpty || title is! String || title.isEmpty) return null;
    if (control != 'file' && control != 'secret') return null;
    return KindInput(
      id: id,
      title: title,
      isFile: control == 'file',
      detail: json['detail'] is String ? json['detail']! as String : null,
      required: json['required'] == true,
    );
  }
}

/// A kind of row a collection may hold (`kinds` of the list's answer): its id, title and the schema and form of what adding one asks,
/// and the inputs it takes beside them.
final class CollectionKind {
  const CollectionKind({required this.id, required this.title, this.description, this.schema, this.form, this.inputs = const []});

  final String id;
  final String title;
  final String? description;
  final Map<String, Object?>? schema;
  final Map<String, Object?>? form;
  final List<KindInput> inputs;

  static CollectionKind? parse(Object? json) {
    if (json is! Map) return null;
    final id = json['id'], title = json['title'];
    if (id is! String || id.isEmpty || title is! String || title.isEmpty) return null;
    return CollectionKind(
      id: id,
      title: title,
      description: json['description'] is String ? json['description']! as String : null,
      schema: json['schema'] is Map ? (json['schema']! as Map).cast<String, Object?>() : null,
      form: json['form'] is Map ? (json['form']! as Map).cast<String, Object?>() : null,
      inputs: [
        if (json['inputs'] is List)
          for (final each in json['inputs']! as List) ?KindInput.parse(each),
      ],
    );
  }
}

/// One row of a collection, as the list's answer words it. It never carries a secret.
final class CollectionRow {
  const CollectionRow({required this.name, required this.kind, required this.state, this.kindTitle, this.details = const [], this.settings = const {}});

  final String name;
  final String kind;
  final String? kindTitle;

  /// What the host says of the row's sign-in or condition.
  final String state;
  final List<String> details;

  /// The values the row was made with, without its secrets: what editing it starts from.
  final Map<String, Object?> settings;

  static CollectionRow? parse(Object? json, String kindMember) {
    if (json is! Map) return null;
    final name = json['name'], state = json['state'];
    if (name is! String || state is! String) return null;
    final kind = json[kindMember];
    final title = json['${kindMember}_title'];
    final raw = json['details'];
    return CollectionRow(
      name: name,
      kind: kind is String ? kind : '',
      state: state,
      kindTitle: title is String ? title : null,
      settings: json['settings'] is Map ? (json['settings']! as Map).cast<String, Object?>() : const {},
      details: [
        if (raw is List)
          for (final item in raw)
            if (item is String && item.isNotEmpty) item,
      ],
    );
  }

  /// What the row's second line says: its kind's title, what it reports of itself and its state.
  String describe(List<CollectionKind> kinds) =>
      [kindTitle ?? kinds.where((each) => each.id == kind).firstOrNull?.title ?? kind, ...details, state].join(' · ');
}

/// What a check of one row answered.
final class CollectionTest {
  const CollectionTest({required this.ok, this.message, this.problem});

  final bool ok;
  final String? message, problem;

  static CollectionTest parse(Object? json) {
    if (json is! Map) return const CollectionTest(ok: false);
    return CollectionTest(
      ok: json['ok'] == true,
      message: json['message'] is String ? json['message']! as String : null,
      problem: json['problem'] is String ? json['problem']! as String : null,
    );
  }
}

/// The rows and kinds a section's collection lists, and the result of the last check of each row.
class CollectionController extends ChangeNotifier {
  CollectionController({required this.sectionId, required this.collection, required this.sections});

  /// The section whose collection this is: what an input is handed to the host under.
  final String sectionId;
  final SectionCollection collection;
  final HostSections sections;

  List<CollectionRow> _rows = const [];
  List<CollectionKind> _kinds = const [];
  final _tests = <String, CollectionTest>{};
  final _testing = <String>{};
  ControlFailed? _denied;
  Object? _failure;
  bool _loading = false, _disposed = false;

  List<CollectionRow> get rows => _rows;
  List<CollectionKind> get kinds => _kinds;
  bool get loading => _loading;

  /// Why the host would not list the rows, as it answered: null when it did.
  ControlFailed? get denied => _denied;

  /// What went wrong reaching the host, when it did not answer.
  Object? get failure => _failure;

  bool get problem => _denied != null || _failure != null;

  CollectionRow? named(String name) => _rows.where((each) => each.name == name).firstOrNull;

  CollectionTest? testOf(String name) => _tests[name];

  bool isTesting(String name) => _testing.contains(name);

  Future<void> refresh() async {
    _loading = true;
    _notify();
    try {
      final answer = await sections.service(collection.list, const {});
      final items = answer is Map ? answer[collection.items] : null;
      final kinds = answer is Map ? answer[collection.kinds] : null;
      _rows = [if (items is List) for (final each in items) ?CollectionRow.parse(each, collection.kindMember)];
      _kinds = [if (kinds is List) for (final each in kinds) ?CollectionKind.parse(each)];
      _denied = null;
      _failure = null;
    } on ControlFailed catch (error) {
      _denied = error;
      _failure = null;
    } on Object catch (error) {
      _denied = null;
      _failure = error;
    } finally {
      _loading = false;
      _notify();
    }
  }

  /// Adds a row; the host's refusal is thrown as it words it, and the list is read again either way.
  Future<void> add(String name, String kind, Map<String, Object?> values) async {
    try {
      await sections.service(collection.add, {'name': name, collection.kindMember: kind, ...values});
    } finally {
      await refresh();
    }
  }

  /// Changes the row [name] in place, keeping its name: the values given replace what the row held, and a secret left out stays
  /// as it was. The host's refusal is thrown as it words it, and the list is read again either way.
  Future<void> edit(String name, String kind, Map<String, Object?> values) async {
    final method = collection.edit;
    if (method == null) return;
    try {
      await sections.service(method, {'name': name, collection.kindMember: kind, ...values});
    } finally {
      _tests.remove(name);
      await refresh();
    }
  }

  /// Checks [name] and keeps what was found for [testOf].
  Future<void> test(String name) async {
    final method = collection.test;
    if (method == null) return;
    _testing.add(name);
    _tests.remove(name);
    _notify();
    CollectionTest result;
    try {
      result = CollectionTest.parse(await sections.service(method, {'name': name}, slow: true));
    } on ControlFailed catch (error) {
      result = CollectionTest(ok: false, problem: error.message);
    } on Object catch (error) {
      result = CollectionTest(ok: false, problem: '$error');
    }
    _testing.remove(name);
    _tests[name] = result;
    _notify();
  }

  /// Hands the host one input of the row [name] (kind [kind]): apart from the row's settings, so it is in no write of them. The host's
  /// refusal (a passphrase that does not open the file) is thrown as it words it, and the list is read again either way.
  Future<void> submitInput(String name, String kind, String input, String value) async {
    try {
      await sections.input(sectionId, name, kind, input, value);
    } finally {
      _tests.remove(name);
      await refresh();
    }
  }

  Future<void> remove(String name) async {
    try {
      await sections.service(collection.remove, {'name': name});
    } finally {
      _tests.remove(name);
      await refresh();
    }
  }

  void _notify() {
    if (!_disposed) notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }
}

/// The rows of a section's collection, each with its check and Remove, and the button that adds one.
class SectionCollectionList extends StatefulWidget {
  const SectionCollectionList({super.key, required this.id, required this.collection, required this.sections});

  final String id;
  final SectionCollection collection;
  final HostSections sections;

  @override
  State<SectionCollectionList> createState() => _SectionCollectionListState();
}

class _SectionCollectionListState extends State<SectionCollectionList> {
  late CollectionController _rows = CollectionController(sectionId: widget.id, collection: widget.collection, sections: widget.sections);

  String get _id => widget.id;

  @override
  void initState() {
    super.initState();
    unawaited(_rows.refresh());
  }

  @override
  void didUpdateWidget(SectionCollectionList oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.sections != widget.sections || oldWidget.collection != widget.collection) {
      _rows.dispose();
      _rows = CollectionController(sectionId: widget.id, collection: widget.collection, sections: widget.sections);
      unawaited(_rows.refresh());
    }
  }

  @override
  void dispose() {
    _rows.dispose();
    super.dispose();
  }

  Future<void> _add() async {
    await showDialog<void>(
      context: context,
      builder: (_) => AddCollectionRowDialog(id: _id, collection: widget.collection, controller: _rows),
    );
  }

  Future<void> _edit(CollectionRow row) async {
    await showDialog<void>(
      context: context,
      builder: (_) => AddCollectionRowDialog(id: _id, collection: widget.collection, controller: _rows, editing: row),
    );
  }

  Future<void> _remove(CollectionRow row) async {
    final t = context.t;
    if (!await confirmRemoval(
      context,
      title: t('collection.remove_title', {'name': row.name}),
      body: widget.collection.removeNote ?? t('collection.remove_body'),
      confirmLabel: t('collection.remove'),
      cancelLabel: t('collection.keep'),
      dialogKey: Key('section-$_id-remove-dialog'),
      cancelKey: null,
      confirmKey: Key('section-$_id-remove-confirm'),
    )) {
      return;
    }
    try {
      await _rows.remove(row.name);
    } on Object catch (error) {
      if (!mounted) return;
      ShellNotices.maybeOf(context)?.show(t('collection.remove_failed', {'name': row.name, 'why': error}), kind: NoticeKind.error);
    }
  }

  String _problem(BuildContext context) {
    final denied = _rows.denied;
    if (denied != null) return denied.code == -32001 ? context.t('collection.denied') : denied.message;
    return context.t('collection.list_failed', {'why': _rows.failure});
  }

  @override
  Widget build(BuildContext context) {
    final collection = widget.collection;
    return ListenableBuilder(
      listenable: _rows,
      builder: (context, _) {
        final scheme = Theme.of(context).colorScheme;
        final canAdd = _rows.kinds.isNotEmpty || !_rows.problem;
        return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          if (_rows.problem)
            Padding(
              padding: const EdgeInsets.only(bottom: 12),
              child: Text(_problem(context), key: Key('section-$_id-collection-problem'), style: TextStyle(color: scheme.error)),
            ),
          Align(
            alignment: Alignment.centerRight,
            child: TextButton.icon(
              key: Key('section-$_id-add'),
              onPressed: _rows.loading || !canAdd ? null : () => unawaited(_add()),
              icon: const Icon(Icons.add, size: 18),
              label: Text(collection.addLabel ?? context.t('collection.add')),
            ),
          ),
          SettingsGroup(
            key: Key('section-$_id-rows'),
            children: [
              if (_rows.rows.isEmpty)
                SettingsRow(
                  title: _rows.loading ? context.t('collection.reading') : (collection.empty ?? context.t('collection.empty')),
                  description: collection.emptyHelp,
                ),
              for (final row in _rows.rows) _row(context, row),
            ],
          ),
        ]);
      },
    );
  }

  Widget _row(BuildContext context, CollectionRow row) {
    final scheme = Theme.of(context).colorScheme;
    final result = _rows.testOf(row.name);
    final testing = _rows.isTesting(row.name);
    final collection = widget.collection;
    return Column(key: Key('section-$_id-row ${row.name}'), crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      SettingsRow(
        title: row.name,
        description: row.describe(_rows.kinds),
        below: testing
            ? LinearProgressIndicator(key: Key('section-$_id-testing'))
            : result == null
                ? null
                : Text(
                    result.ok ? (result.message ?? context.t('collection.test_ok')) : (result.problem ?? context.t('collection.test_failed')),
                    key: Key('section-$_id-test-result ${row.name}'),
                    style: TextStyle(color: result.ok ? scheme.primary : scheme.error),
                  ),
        control: Row(mainAxisSize: MainAxisSize.min, children: [
          if (collection.test != null)
            OutlinedButton(
              key: Key('section-$_id-test ${row.name}'),
              onPressed: testing ? null : () => unawaited(_rows.test(row.name)),
              child: Text(collection.testLabel ?? context.t('collection.test')),
            ),
          if (collection.edit != null)
            IconButton(
              key: Key('section-$_id-edit ${row.name}'),
              tooltip: context.t('collection.edit'),
              icon: const Icon(Icons.edit_outlined, size: 20),
              onPressed: testing ? null : () => unawaited(_edit(row)),
            ),
          IconButton(
            key: Key('section-$_id-remove ${row.name}'),
            tooltip: context.t('collection.remove'),
            icon: Icon(Icons.delete_outline, size: 20, color: scheme.error),
            onPressed: testing ? null : () => unawaited(_remove(row)),
          ),
        ]),
      ),
    ]);
  }
}

/// Adds one row from the kind the person picks, asking for what that kind's schema and form describe; with [editing], changes that
/// row instead, its name and kind fixed and its values as they are.
class AddCollectionRowDialog extends StatefulWidget {
  const AddCollectionRowDialog({super.key, required this.id, required this.collection, required this.controller, this.editing});

  final String id;
  final SectionCollection collection;
  final CollectionController controller;
  final CollectionRow? editing;

  @override
  State<AddCollectionRowDialog> createState() => _AddCollectionRowDialogState();
}

class _AddCollectionRowDialogState extends State<AddCollectionRowDialog> {
  final _name = TextEditingController();
  final _values = <String, Map<String, Object?>>{};

  /// The controller of each kind's form, by the kind's id, so that going back to a kind finds what was typed in it.
  final _forms = <String, SharedFormController>{};
  String? _kindId;
  int _generation = 0;
  String? _problem;
  bool _saving = false;

  /// What the person typed or picked for each input of the kind, by id. A refusal keeps all of it, so they try again from here.
  final _secrets = <String, TextEditingController>{};
  final _picked = <String, PickedFile>{};

  /// The inputs the host already took, and whether the row's values are written: after a refused input the row exists, and trying
  /// again sends only what is left.
  final _sent = <String>{};
  bool _written = false;

  String get _id => widget.id;

  @override
  void initState() {
    super.initState();
    final editing = widget.editing;
    if (editing == null) {
      _kindId = widget.controller.kinds.firstOrNull?.id;
    } else {
      _kindId = editing.kind;
      _name.text = editing.name;
      _values[editing.kind] = {...editing.settings};
    }
  }

  @override
  void dispose() {
    _name.dispose();
    for (final field in _secrets.values) {
      field.dispose();
    }
    for (final controller in _forms.values) {
      controller.dispose();
    }
    super.dispose();
  }

  TextEditingController _secretField(String input) => _secrets.putIfAbsent(input, TextEditingController.new);

  Future<void> _pick(KindInput input) async {
    final file = await localFilePicker(context);
    if (file != null && mounted) setState(() => _picked[input.id] = file);
  }

  CollectionKind? get _kind {
    final kinds = widget.controller.kinds;
    return kinds.where((each) => each.id == _kindId).firstOrNull ?? kinds.firstOrNull;
  }

  Future<void> _submit() async {
    final name = _name.text.trim();
    final t = context.t;
    if (name.isEmpty) return setState(() => _problem = t('collection.name_needed'));
    if (widget.editing == null && !_written && widget.controller.named(name) != null) return setState(() => _problem = t('collection.name_taken'));
    final kind = _kind;
    if (kind == null) return setState(() => _problem = t('collection.no_kinds'));
    // What a kind needs besides its form is said before the host is asked.
    for (final input in kind.inputs) {
      final given = input.isFile ? _picked.containsKey(input.id) : (_secrets[input.id]?.text.isNotEmpty ?? false);
      if (input.required && widget.editing == null && !given && !_sent.contains(input.id)) {
        return setState(() => _problem = t('collection.input_needed', {'title': input.title}));
      }
    }

    final schema = kind.schema ?? const {};
    final typed = _values[kind.id] ?? const {};
    final controller = _forms.putIfAbsent(kind.id, SharedFormController.new);
    if (schema.isNotEmpty && !controller.check()) return setState(() => _problem = t('form.fix'));

    final values = schema.isEmpty ? typed : controller.values();
    setState(() {
      _problem = null;
      _saving = true;
    });
    try {
      // The row's values are written without any input: they go to the host apart, bound to the request they come on.
      if (widget.editing == null && !_written) {
        await widget.controller.add(name, kind.id, values);
        _written = true;
      } else if (widget.controller.collection.edit != null) {
        await widget.controller.edit(name, kind.id, values);
      }
      for (final input in kind.inputs) {
        if (_sent.contains(input.id)) continue;
        final String? value;
        if (input.isFile) {
          final file = _picked[input.id];
          value = file == null ? null : fileValue(file);
        } else {
          final text = _secrets[input.id]?.text;
          value = text == null || text.isEmpty ? null : text;
        }
        if (value == null) continue;
        await widget.controller.submitInput(name, kind.id, input.id, value);
        _sent.add(input.id);
        // What was typed does not stay once the host has it.
        _secrets[input.id]?.clear();
        _picked.remove(input.id);
      }
      if (mounted) Navigator.of(context).pop();
    } on ControlFailed catch (error) {
      if (mounted) setState(() => _problem = error.message);
    } on Object catch (error) {
      if (mounted) setState(() => _problem = '$error');
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  /// One input of the kind, in place in the form: a button that picks a file of this device and says which it picked, or a field that
  /// hides what is typed. A sent input says so, and is not asked again.
  Widget _inputControl(BuildContext context, CollectionKind kind, KindInput input) {
    final t = context.t;
    final key = 'section-$_id-input-${input.id}';
    final sent = _sent.contains(input.id);
    return Padding(
      padding: const EdgeInsets.only(top: 12),
      child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        if (input.isFile)
          Row(children: [
            Expanded(
              child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                Text(input.title, style: Theme.of(context).textTheme.bodyMedium),
                Text(
                  sent ? t('collection.input_sent') : (_picked[input.id]?.name ?? t('collection.no_file')),
                  key: Key('$key-file'),
                  style: Theme.of(context).textTheme.bodySmall,
                ),
              ]),
            ),
            OutlinedButton(key: Key('$key-pick'), onPressed: _saving || sent ? null : () => unawaited(_pick(input)), child: Text(t('collection.pick_file'))),
          ])
        else
          TextField(
            key: Key(key),
            controller: _secretField(input.id),
            enabled: !sent && !_saving,
            obscureText: true,
            enableSuggestions: false,
            autocorrect: false,
            enableIMEPersonalizedLearning: false,
            decoration: InputDecoration(labelText: input.title, helperText: sent ? t('collection.input_sent') : null),
            onSubmitted: (_) => unawaited(_submit()),
          ),
        if (input.detail case final detail?) Padding(padding: const EdgeInsets.only(top: 4), child: Text(detail, style: Theme.of(context).textTheme.bodySmall)),
      ]),
    );
  }

  @override
  Widget build(BuildContext context) {
    final t = context.t;
    final kinds = widget.controller.kinds;
    final kind = _kind;
    final schema = kind?.schema ?? const {};
    final form = kind?.form ?? const {};
    return AlertDialog(
      key: Key('section-$_id-add-dialog'),
      title: Text(widget.editing != null ? t('collection.edit') : (widget.collection.addLabel ?? t('collection.add'))),
      content: SizedBox(
        width: 460,
        child: SingleChildScrollView(
          // Room for the label over the first box, which the scroll would cut.
          padding: const EdgeInsets.only(top: 8),
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            TextField(
              key: Key('section-$_id-name'),
              controller: _name,
              readOnly: widget.editing != null || _written,
              decoration: InputDecoration(labelText: t('collection.name')),
              textInputAction: TextInputAction.next,
            ),
            if (kinds.isNotEmpty) ...[
              const SizedBox(height: 12),
              DropdownButtonFormField<String>(
                key: Key('section-$_id-kind-picker'),
                isExpanded: true,
                initialValue: kind?.id,
                decoration: InputDecoration(labelText: widget.collection.kindLabel ?? t('collection.kind')),
                items: [for (final each in kinds) DropdownMenuItem<String>(value: each.id, child: Text(each.title))],
                onChanged: _saving || widget.editing != null || _written
                    ? null
                    : (id) => setState(() {
                          _kindId = id;
                          _generation++;
                          _problem = null;
                        }),
              ),
              if (kind?.description case final description?)
                Padding(padding: const EdgeInsets.only(top: 6), child: Text(description, style: Theme.of(context).textTheme.bodySmall)),
            ] else
              Padding(padding: const EdgeInsets.only(top: 12), child: Text(t('collection.no_kinds'))),
            if (kind != null && schema.isNotEmpty) ...[
              const SizedBox(height: 8),
              SharedForm(
                key: ValueKey('$_id-${kind.id}-$_generation'),
                controller: _forms.putIfAbsent(kind.id, SharedFormController.new),
                schema: schema,
                form: form,
                values: _values[kind.id] ?? const {},
                unsetChoice: true,
                onChanged: (values) => _values[kind.id] = values,
                onSubmitted: (_) => unawaited(_submit()),
              ),
              if (widget.editing != null)
                Padding(padding: const EdgeInsets.only(top: 6), child: Text(t('collection.edit_hint'), style: Theme.of(context).textTheme.bodySmall)),
            ],
            if (kind != null)
              for (final input in kind.inputs) _inputControl(context, kind, input),
            if (_problem != null) ...[
              const SizedBox(height: 10),
              Text(
                _problem!,
                key: Key('section-$_id-add-problem'),
                style: Theme.of(context).textTheme.bodySmall?.copyWith(color: Theme.of(context).colorScheme.error),
              ),
            ],
          ]),
        ),
      ),
      actions: [
        TextButton(onPressed: _saving ? null : () => Navigator.of(context).pop(), child: Text(t('common.cancel'))),
        FilledButton(
          key: Key('section-$_id-add-submit'),
          onPressed: _saving || kind == null ? null : _submit,
          child: widget.editing != null
              ? Text(_saving ? t('collection.saving') : t('collection.edit_confirm'))
              : Text(_saving ? t('collection.adding') : t('collection.add_confirm')),
        ),
      ],
    );
  }
}
