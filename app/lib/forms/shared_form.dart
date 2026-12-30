/// A form drawn by guatiao's own widgets (`IntakeFormView`), in the app's look and words: the settings row each member is drawn in, the
/// app's text in English and Spanish, the choices the host offers by a member's `widget`, the notes and refusals the host puts under a
/// member, the entry that gives a secret to a setting (`x-from-secret`), and a secret the host holds (`[redacted]`).
///
/// It is a layer over the widgets and no second renderer: what a member holds, how it is read and what it is checked against are
/// guatiao's. A caller makes a [SharedFormController], draws a [SharedForm] with it, and asks the controller whether the form can be
/// kept ([SharedFormController.check]) and what it holds ([SharedFormController.values]).
///
/// Guatiao's functions have to be there before a form is made ([loadGuatiao]): the form says so in words where it would be, and
/// draws once they are.
library;

import 'dart:async';

import 'package:guatiao_flutter/guatiao_flutter.dart';
import 'package:material_ui/material_ui.dart';

import '../desktop/control_client.dart' show FieldRefusal;
import '../l10n/app_text.dart';
import '../settings/settings_row.dart';
import 'form_paths.dart';
import 'form_types.dart';
import 'form_words.dart';
import 'guatiao_library.dart';

export 'form_types.dart';

/// What a caller keeps of one [SharedForm]: whether it is drawn yet, what is wrong with it and what it holds.
class SharedFormController extends ChangeNotifier {
  FormModel? _model;
  Map<String, Object?> _schema = const {};
  Set<String> _byTheApp = const {};
  Map<String, String> _problems = const {};
  Map<String, SecretSource?> _sources = const {};

  bool _nothingToAsk = false;

  /// Whether the form has been made: guatiao's functions were found and the schema and the form fit (or it has nothing to ask).
  bool get ready => _model != null || _nothingToAsk;

  /// What is wrong with each member, by its path, as the last [check] found it.
  Map<String, String> get problems => _problems;

  /// Puts the host's refusal of a saved secret under the field that asks for it.
  void refuse(FieldRefusal refused, AppText text) {
    _problems = {refused.member: text('form.enterAgain', {'setting': titleOf(refused.setting)})};
    notifyListeners();
  }

  /// The title of the member [name], or [name] where the schema gives it none.
  String titleOf(String name) {
    final properties = _schema['properties'];
    final field = properties is Map ? properties[name] : null;
    final title = field is Map ? field['title'] : null;
    return title is String ? title : name;
  }

  /// Where each member marked `x-from-secret` comes from now, by its name.
  Map<String, SecretSource?> get sources => _sources;

  /// Checks what the form holds, and shows what is wrong at the members that are wrong: a shown member that is needed and holds
  /// nothing (one with a default does not need one), a number or text its schema refuses. A secret the host holds is held, not
  /// checked; a member that comes from another secret is the app's own and is left out. Answers whether nothing is wrong.
  bool check() {
    final model = _model;
    if (_nothingToAsk) return true;
    if (model == null) return false;
    _problems = _found(model);
    notifyListeners();
    return _problems.isEmpty;
  }

  /// What [check] would answer, saying nothing at the members: for a button that waits on a form nothing was typed into yet.
  bool get acceptable => _nothingToAsk || switch (_model) { final model? => _found(model).isEmpty, null => false };

  Map<String, String> _found(FormModel model) {
    final held = model.shownValue();
    return {
      for (final MapEntry(:key, :value) in model.check(placeholder: secretPlaceholder, except: _byTheApp).entries)
        if (!inBlankRow(_schema, held, key)) key: value,
    };
  }

  /// What the form holds, to keep: the members shown now that have a value, a secret as it was typed, and a secret the host holds as
  /// [secretPlaceholder] whether it is shown or not, so that saving does not forget it. Empty until the form is made.
  Map<String, Object?> values() {
    final model = _model;
    return model == null ? const {} : keptValues(_schema, model.shownValue());
  }

  /// Whether the member [key] is shown now, by the form's own conditions.
  bool isShown(String key) => _model?.isVisible('', key) ?? false;

  /// What the form holds as it stands, the members nobody declared and the empty ones included, for a caller that keeps the whole of what
  /// it was given. Empty until the form is made.
  Map<String, Object?> everything() => _model?.shownValue() ?? const {};

  /// Puts [value] in the member [key], as if the person had typed it.
  void fill(String key, Object? value) => _model?.setValue(key, value);

  void _attachNothing() {
    _nothingToAsk = true;
    _model = null;
    _problems = const {};
  }

  void _attach(FormModel model, Map<String, Object?> schema, Set<String> byTheApp, Map<String, SecretSource?> sources) {
    _nothingToAsk = false;
    _model = model;
    _schema = schema;
    _byTheApp = byTheApp;
    _sources = sources;
    _problems = const {};
  }

  /// Lets go of [model] when the controller still holds it: a form drawn again for the same controller has already taken its place.
  void _detach(FormModel? model) {
    if (identical(_model, model)) _model = null;
  }

  void _source(String key, SecretSource? source) {
    _sources = {..._sources, key: source};
    notifyListeners();
  }
}

/// One form: [schema] a guatiao schema, [form] the guatiao-intake form it is shown with (sections, a member's widget, placeholder,
/// unit and `visibleWhen`; empty to take the one the schema implies) and [values] what it starts with.
///
/// The key of each member's control is `form-field-<member>` (guatiao's), and `form-from-<member>` and `form-from-name-<member>` for
/// the choice of where a member marked `x-from-secret` comes from.
class SharedForm extends StatefulWidget {
  const SharedForm({
    super.key,
    required this.controller,
    required this.schema,
    this.form = const {},
    this.values = const {},
    this.onChanged,
    this.choices = const {},
    this.notes = const {},
    this.unsetChoice = false,
    this.unsetWithDefault = false,
    this.onSubmitted,
    this.textPrefix,
    this.enabled = true,
    this.sources = const {},
    this.sourceChoices = const [],
    this.onSource,
    this.sourceNamePrefix = '',
  });

  final SharedFormController controller;
  final Map<String, Object?> schema, form;

  /// What the form starts with: a secret the host holds is the [secretPlaceholder].
  final Map<String, Object?> values;

  /// Told what the form holds ([SharedFormController.values]) at each change.
  final ValueChanged<Map<String, Object?>>? onChanged;

  /// The values a member may be given, by the widget hint that asks for them: a member whose form says `widget: "<name>"` is drawn as
  /// a pick from `choices["<name>"]` when that is given.
  final Map<String, List<SchemaChoice>> choices;

  /// What is said under a member, by its name: a rule of the person's policy that reports its value, or refuses it.
  final Map<String, SchemaNote> notes;

  /// Draws an optional boolean as a choice of not set, yes and no, for when a value not given means something of its own.
  final bool unsetChoice;

  /// When [unsetChoice] is true, draws a defaulted optional boolean as a choice too (not set, yes, no) rather than a switch
  /// showing its default, for forms where leaving a flag unset passes a layer below or the command's own choice.
  final bool unsetWithDefault;

  /// Hears Enter in a one-line box, with the member's path.
  final ValueChanged<String>? onSubmitted;

  /// Where the app's own words for the members are looked up: `<textPrefix>.<member>` for a title and `<textPrefix>.<member>.help` for
  /// a description, each used in place of the schema's where the app has one.
  final String? textPrefix;

  /// False draws every control disabled.
  final bool enabled;

  /// Where each member marked `x-from-secret` comes from now, the entries that may give one, who is told of a change, and what the
  /// name of a secret starts with when an entry is first chosen (`<prefix>_<member>`).
  final Map<String, SecretSource> sources;
  final List<SecretSourceChoice> sourceChoices;
  final void Function(String key, SecretSource? source)? onSource;
  final String sourceNamePrefix;

  @override
  State<SharedForm> createState() => _SharedFormState();
}

class _SharedFormState extends State<SharedForm> {
  FormModel? _model;
  GuatiaoUnavailable? _unavailable;
  String? _unfit;
  bool _started = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    // The words are the language the person reads when the form is made; the language does not change under an open form.
    if (_started) return;
    _started = true;
    if (_properties.isEmpty) {
      // A schema with no members asks for nothing, so there is nothing to draw and no need of guatiao's functions.
      widget.controller._attachNothing();
    } else if (guatiaoIsReady) {
      _make();
    } else {
      loadGuatiao().then((_) {
        if (mounted) setState(_make);
      }, onError: (Object error) {
        if (mounted) setState(() => _unavailable = error is GuatiaoUnavailable ? error : GuatiaoUnavailable('form.unavailable.native', '$error'));
      });
    }
  }

  void _make() {
    try {
      final words = CanoaFormWords(AppText.of(context), textPrefix: widget.textPrefix, unsetOf: _unsetOf);
      final model = FormModel(
        schema: widget.schema,
        form: widget.form.isEmpty ? null : widget.form,
        value: {for (final MapEntry(:key, :value) in widget.values.entries) if (!_fromSecretField(key)) key: value},
        words: words,
      );
      final byTheApp = {for (final key in _properties.keys) if (_fromSecretField(key)) key};
      model.addListener(_changed);
      widget.controller._attach(model, widget.schema, byTheApp, {...widget.sources});
      _model = model;
    } on StateError catch (error) {
      _unfit = error.message;
    } on ArgumentError catch (error) {
      _unfit = '${error.message}';
    }
  }

  Map<String, Object?> get _properties {
    final found = widget.schema['properties'];
    return found is Map ? found.cast<String, Object?>() : const {};
  }

  bool _fromSecretField(String key) {
    final field = _properties[key];
    return field is Map && field['x-from-secret'] == true;
  }

  void _changed() {
    final model = _model;
    if (model != null && widget.onChanged != null) widget.onChanged!(model.shownValue());
  }

  @override
  void dispose() {
    widget.controller._detach(_model);
    _model?.removeListener(_changed);
    _model?.dispose();
    super.dispose();
  }

  FieldChoices? _choicesFor(FormFieldSlot slot) {
    final name = slot.widget;
    // The empty one is the member left unset, which the form offers itself under the name [_unsetOf] gives.
    final picks = name == null ? null : widget.choices[name]?.where((pick) => pick.value.isNotEmpty);
    if (picks == null) return null;
    return FieldChoices(
      [for (final pick in picks) pick.value],
      labels: {for (final pick in picks) pick.value: pick.label},
      details: {for (final pick in picks) if (pick.detail != null) pick.value: pick.detail!},
    );
  }

  /// The label of the empty value among what is offered for the member at [path], by the widget hint its form gives.
  String? _unsetOf(String path) {
    Object? hints = {'form': widget.form};
    for (final step in path.replaceAll(RegExp(r'\[[^\]]*\]'), '').split('.')) {
      hints = switch (hints) {
        {'form': {'fields': final Map<Object?, Object?> fields}} => fields[step],
        _ => null,
      };
    }
    final name = hints is Map ? hints['widget'] : null;
    return widget.choices[name]?.where((pick) => pick.value.isEmpty).firstOrNull?.label;
  }

  /// Whether each entry of the list or map with [schema] is few enough plain members to stand on one line.
  static bool _isShort(FieldSchema schema) {
    final members = schemaProperties(schema.node.cast<String, Object?>()).values;
    return members.isNotEmpty && members.length <= 3 && members.every((member) => member is Map && const {'string', 'integer', 'number'}.contains(member['type']));
  }

  /// An entry of a list of a few plain members is one line, where there is room for it: each member's box with its name over it, then the
  /// buttons that move and remove the entry.
  Widget _entry(BuildContext context, FormEntrySlot entry, Widget standard) {
    if (!_isShort(entry.schema) || entry.advanced.isNotEmpty || MediaQuery.sizeOf(context).width < 700) return standard;
    return _OneLine(
      child: Semantics(
        container: true,
        label: entry.title,
        child: Padding(
          padding: const EdgeInsets.symmetric(vertical: 4),
          child: Row(crossAxisAlignment: CrossAxisAlignment.end, children: [
            for (final member in entry.members.values) Expanded(child: Padding(padding: const EdgeInsets.only(right: 12), child: member)),
            ...entry.buttons,
          ]),
        ),
      ),
    );
  }

  /// The row a member is drawn in: its title and description on the left and its control at the right edge, a control with members
  /// of its own (a group, a list, a map) under them; what the host says of the member, and what is wrong with it, under that.
  Widget _row(BuildContext context, FormFieldSlot slot, Widget control, {bool? sideBySide}) {
    final theme = Theme.of(context);
    final schema = slot.schema;
    final wide = sideBySide == true ? false : schema.hasMembers || schema.isList || schema.isOpenMap || schema.memberArm != null || schema.oneOrManyArm != null || schema.variantTag != null;
    final note = widget.notes[slot.path];
    final problem = slot.problem;
    final said = note != null && !note.refused ? note.text : null;
    // A member of an entry of a list is one short row: the list says above it what its entries are, and the member's own help, the same in
    // each entry, shows when it is pointed at.
    final inEntry = slot.path.contains('[') && !wide;
    final helpStyle = theme.textTheme.bodySmall?.copyWith(color: theme.colorScheme.onSurfaceVariant);
    final row = SettingsRow(
      title: slot.title,
      description: slot.help.isEmpty || inEntry ? null : FormProse.plain(slot.help),
      descriptionWidget: slot.help.isEmpty || inEntry ? null : FormProse(slot.help, style: helpStyle),
      titleHeard: false,
      control: wide ? null : SizedBox(width: slot.widget != null && widget.choices.containsKey(slot.widget) ? 320 : 280, child: control),
      below: wide || problem != null || said != null
          ? Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
              if (wide) control,
              if (problem != null)
                ExcludeSemantics(
                  child: _Problem(problem, path: slot.path, first: widget.controller.problems.keys.firstOrNull == slot.path),
                ),
              if (said != null)
                ExcludeSemantics(
                  child: FormProse(said, key: Key('form-said-${slot.path}'), style: helpStyle),
                ),
            ])
          : null,
    );
    if (!inEntry) return row;
    return Builder(builder: (context) {
      final drawn = !_OneLine.around(context)
          ? row
          : Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
              ExcludeSemantics(child: Text(slot.title, style: theme.textTheme.bodySmall?.copyWith(color: theme.colorScheme.onSurfaceVariant))),
              const SizedBox(height: 4),
              control,
              if (problem != null)
                ExcludeSemantics(
                  child: _Problem(problem, path: slot.path, first: widget.controller.problems.keys.firstOrNull == slot.path),
                ),
            ]);
      if (slot.help.isEmpty) return drawn;
      // A long account stays a short column beside the row, not a line as wide as the window.
      return Tooltip(
        message: FormProse.plain(slot.help),
        waitDuration: const Duration(milliseconds: 500),
        excludeFromSemantics: true,
        constraints: const BoxConstraints(maxWidth: 420),
        child: drawn,
      );
    });
  }

  /// Whether the member is a list of texts that nothing offers, which is written a line at a time, as it always was.
  bool _linesOf(FormFieldSlot slot) {
    final items = slot.schema.items;
    return slot.schema.isList &&
        items != null &&
        items.isText &&
        !items.hasMembers &&
        items.choices == null &&
        items.suggestions == null &&
        !slot.sensitive &&
        _choicesFor(slot) == null;
  }

  Widget _field(BuildContext context, FormFieldSlot slot, Widget standard) {
    if (_linesOf(slot)) return _row(context, slot, _LinesField(key: Key('form-field-${slot.path}'), slot: slot, enabled: widget.enabled), sideBySide: true);
    if (widget.unsetChoice && !widget.unsetWithDefault && slot.schema.isBool && !slot.required && slot.schema.hasDefault) {
      return _defaultedSwitch(context, slot);
    }
    if (slot.schema.node['x-from-secret'] != true) return standard;
    final key = slot.path;
    return _row(
      context,
      slot,
      _SecretSourceField(
        key: Key('form-from-source-$key'),
        member: key,
        source: widget.controller.sources[key],
        choices: widget.sourceChoices,
        fallbackName: widget.sourceNamePrefix.isEmpty ? key : '${widget.sourceNamePrefix}_$key',
        onSource: (source) {
          widget.controller._source(key, source);
          widget.onSource?.call(key, source);
        },
      ),
    );
  }

  /// Draws an optional boolean with a schema default as a switch showing the default, used when [unsetChoice] is on and "not set"
  /// means nothing of its own ([unsetWithDefault] is false).
  Widget _defaultedSwitch(BuildContext context, FormFieldSlot slot) {
    final held = slot.value;
    final on = held is bool ? held : slot.schema.defaultValue == true;
    final editable = slot.enabled && !slot.schema.readOnly;
    void set(bool? value) => slot.setValue(value == true);
    final words = CanoaFormWords(AppText.of(context), textPrefix: widget.textPrefix, unsetOf: _unsetOf);
    final title = slot.required ? words.requiredTitle(slot.title) : slot.title;
    final said = [
      FormProse.plain(slot.help),
      ?slot.problem,
      if (slot.note case final note?) FormProse.plain(note),
    ].where((text) => text.isNotEmpty).join('\n');
    return Padding(
      padding: const EdgeInsets.only(bottom: 12),
      child: _row(
        context,
        slot,
        Semantics(
          container: true,
          label: title,
          hint: said.isEmpty ? null : said,
          child: Align(
            key: Key('form-field-${slot.path}'),
            alignment: AlignmentDirectional.centerStart,
            child: slot.widget == 'checkbox'
                ? Checkbox(value: on, onChanged: editable ? set : null)
                : Switch(value: on, onChanged: editable ? set : null),
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final text = AppText.of(context);
    final model = _model;
    if (_properties.isEmpty) return const SizedBox.shrink();
    if (model == null) {
      final words = _unavailable != null
          ? text(_unavailable!.key, {'why': _unavailable!.why})
          : _unfit != null
              ? text('form.unfit', {'why': _unfit})
              : text('form.loading');
      final failed = _unavailable != null || _unfit != null;
      return Padding(
        padding: const EdgeInsets.all(16),
        child: Text(
          words,
          key: Key(failed ? 'form-unavailable' : 'form-loading'),
          style: failed ? TextStyle(color: Theme.of(context).colorScheme.error) : null,
        ),
      );
    }
    return ListenableBuilder(
      listenable: widget.controller,
      builder: (context, _) {
        final refused = {
          for (final MapEntry(:key, :value) in widget.notes.entries)
            if (value.refused) key: value.text,
        };
        final choose = FormPaths.of(context);
        return IntakeFormView(
          model: model,
          onPickPath: choose == null ? null : (_, _, kind) => choose(context, kind),
          enabled: widget.enabled,
          choicesFor: widget.choices.isEmpty ? null : _choicesFor,
          problems: {...widget.controller.problems, ...refused},
          notes: const {},
          unsetChoice: widget.unsetChoice,
          onSubmitted: widget.onSubmitted,
          fieldBuilder: _field,
          entryBuilder: _entry,
          newEntry: (list) => newRow(switch (list.schema.node['items']) {
            final Map<Object?, Object?> entry => entry.cast<String, Object?>(),
            _ => const {},
          }),
          frame: _row,
        );
      },
    );
  }
}

/// What is wrong with a member. The first of a form's is scrolled into view as it appears: on a phone it is often under the fold.
class _Problem extends StatefulWidget {
  const _Problem(this.text, {required this.path, required this.first});

  final String text, path;
  final bool first;

  @override
  State<_Problem> createState() => _ProblemState();
}

class _ProblemState extends State<_Problem> {
  @override
  void initState() {
    super.initState();
    if (!widget.first) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) unawaited(Scrollable.ensureVisible(context, alignment: 0.5, duration: const Duration(milliseconds: 150)));
    });
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Text(widget.text, key: Key('form-problem-${widget.path}'), style: theme.textTheme.bodySmall?.copyWith(color: theme.colorScheme.error));
  }
}

/// Says to the members under it that they are drawn on one line, each with its name over its box.
class _OneLine extends InheritedWidget {
  const _OneLine({required super.child});

  static bool around(BuildContext context) => context.dependOnInheritedWidgetOfExactType<_OneLine>() != null;

  @override
  bool updateShouldNotify(_OneLine old) => false;
}

/// A list of texts in one box, an entry to a line: a blank line is no entry and a line is kept without the space around it. Enter makes
/// the next line.
class _LinesField extends StatefulWidget {
  const _LinesField({super.key, required this.slot, required this.enabled});

  final FormFieldSlot slot;
  final bool enabled;

  @override
  State<_LinesField> createState() => _LinesFieldState();
}

class _LinesFieldState extends State<_LinesField> {
  late final _text = TextEditingController(text: switch (widget.slot.value) {
    final List<Object?> held => held.join('\n'),
    _ => '',
  });

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final slot = widget.slot;
    // The box says what it holds to a screen reader and the page's accessibility tree, as the other controls do by their title.
    return Semantics(
      label: slot.title,
      child: TextField(
        controller: _text,
        enabled: widget.enabled && slot.enabled,
        minLines: 1,
        maxLines: 4,
        keyboardType: TextInputType.multiline,
        decoration: InputDecoration(isDense: true, hintText: slot.hints.placeholder, suffixText: slot.hints.unit),
        onChanged: (text) => slot.setValue([for (final line in text.split('\n')) if (line.trim().isNotEmpty) line.trim()]),
      ),
    );
  }
}

/// The choice of where a setting that is another secret comes from: not set, or an entry and the name of the secret there.
class _SecretSourceField extends StatefulWidget {
  const _SecretSourceField({super.key, required this.member, required this.source, required this.choices, required this.fallbackName, required this.onSource});

  final String member, fallbackName;
  final SecretSource? source;
  final List<SecretSourceChoice> choices;
  final ValueChanged<SecretSource?> onSource;

  @override
  State<_SecretSourceField> createState() => _SecretSourceFieldState();
}

class _SecretSourceFieldState extends State<_SecretSourceField> {
  late final _name = TextEditingController(text: widget.source?.name ?? widget.fallbackName);

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final text = AppText.of(context);
    final entries = [for (final choice in widget.choices) choice.entry];
    final source = widget.source;
    final chosen = source != null && entries.contains(source.entry) ? source.entry : null;
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
      DropdownButton<String?>(
        key: Key('form-from-${widget.member}'),
        isExpanded: true,
        value: chosen,
        hint: Text(text('form.from_not_set')),
        items: [
          DropdownMenuItem<String?>(value: null, child: Text(text('form.from_not_set'))),
          for (final choice in widget.choices) DropdownMenuItem<String?>(value: choice.entry, child: Text(choice.label)),
        ],
        onChanged: (entry) => widget.onSource(entry == null ? null : SecretSource(entry, _name.text.trim())),
      ),
      if (chosen != null)
        TextField(
          key: Key('form-from-name-${widget.member}'),
          controller: _name,
          decoration: InputDecoration(isDense: true, labelText: text('form.from_name'), helperText: text('form.from_name_help')),
          onChanged: (name) => widget.onSource(SecretSource(chosen, name.trim())),
        ),
    ]);
  }
}
