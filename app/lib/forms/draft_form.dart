/// Canoa's forms: a guatiao `FormModel` drawn by caney's `CaneyForm`, with what Canoa has over it: a check for a form that stands
/// under a button of the caller's, a setting that is another secret (`x-from-secret`), a secret the host holds (`[redacted]`), the
/// choices the host offers by a member's `widget`, and what the host says under a member.
///
/// A caller that keeps its own button makes a [FormDraft], draws a [DraftForm] with it, and asks the draft whether the form can be
/// kept ([FormDraft.check]) and what it holds ([FormDraft.values]); one that gives [DraftForm.onSave] has caney's Save button.
/// Guatiao's functions have to be there before a model is made ([loadGuatiao]): the form
/// says so where it would be, and draws once they are.
library;

import 'dart:async';

import 'package:caney_forms/caney_forms.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../desktop/control_client.dart' show FieldRefusal;
import '../l10n/app_text.dart';
import 'form_paths.dart';
import 'form_types.dart';
import 'form_words.dart';
import 'guatiao_library.dart';

export 'form_types.dart';

/// What a caller keeps of one [DraftForm]: whether it is drawn yet, what is wrong with it and what it holds.
class FormDraft extends ChangeNotifier {
  FormModel? _model;
  Map<String, Object?> _schema = const {};
  Set<String> _byTheApp = const {};
  Map<String, String> _problems = const {};
  Map<String, SecretSource?> _sources = const {}, _began = const {};
  // What each wrong member held when it was judged, and whether one has been changed since.
  Map<String, String?> _judged = const {};
  bool _dropped = false, _nothingToAsk = false, _disposed = false;

  /// Whether the form has been made: guatiao's functions were found and the schema and the form fit (or it has nothing to ask).
  bool get ready => _model != null || _nothingToAsk;

  /// What is wrong with each member, by its path, as the last [check] found it.
  Map<String, String> get problems => _problems;

  /// Where each member marked `x-from-secret` comes from now, by its name.
  Map<String, SecretSource?> get sources => _sources;

  /// Puts the host's refusal of a saved secret under the field that asks for it.
  void refuse(FieldRefusal refused, AppText text) =>
      _judge({refused.member: text('form.enterAgain', {'setting': titleOf(refused.setting)})});

  /// The title of the member [name], or [name] where the schema gives it none.
  String titleOf(String name) {
    final field = schemaProperties(_schema)[name];
    final title = field is Map ? field['title'] : null;
    return title is String ? title : name;
  }

  /// Checks what the form holds, and shows what is wrong at the members that are wrong: a shown member that is needed and holds
  /// nothing (one with a default does not need one), a number or text its schema refuses. A secret the host holds is held, not
  /// checked; a member that comes from another secret is the app's own and is left out. Answers whether nothing is wrong.
  bool check() {
    final model = _model;
    if (_nothingToAsk) return true;
    if (model == null) return false;
    final found = _found(model);
    _judge(found);
    return found.isEmpty;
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

  // The form drops a message once its member is changed, and takes a judgement only when it differs from the last one it was given:
  // the same judgement, made again after such a change, is given after a frame of none.
  void _judge(Map<String, String> found) {
    final again = _dropped && found.isNotEmpty && mapEquals(found, _problems);
    _dropped = false;
    _judged = {for (final path in found.keys) path: _model?.text(path)};
    _problems = again ? const {} : found;
    notifyListeners();
    if (!again) return;
    WidgetsBinding.instance
      ..addPostFrameCallback((_) {
        if (_disposed) return;
        _problems = found;
        notifyListeners();
      })
      ..ensureVisualUpdate();
  }

  /// What the form holds, to keep: the members shown now that have a value, a secret as it was typed, and a secret the host holds as
  /// [secretPlaceholder] whether it is shown or not, so that saving does not forget it. Empty until the form is made.
  Map<String, Object?> values() {
    final model = _model;
    return model == null ? const {} : keptValues(_schema, model.shownValue());
  }

  /// Where the members that are shown come from, the ones that name an entry and a secret in it.
  Map<String, SecretSource> given() => {
    for (final MapEntry(:key, :value) in _sources.entries)
      if (value != null && value.entry.isNotEmpty && value.name.isNotEmpty && isShown(key)) key: value,
  };

  /// Whether the member [key] is shown now, by the form's own conditions.
  bool isShown(String key) => _model?.isVisible('', key) ?? false;

  /// What the form holds as it stands, the members nobody declared and the empty ones included, for a caller that keeps the whole of what
  /// it was given. Empty until the form is made.
  Map<String, Object?> everything() => _model?.shownValue() ?? const {};

  /// Puts [value] in the member [key], as if the person had typed it.
  void fill(String key, Object? value) => _model?.setValue(key, value);

  void _source(String key, SecretSource? source) {
    _sources = {..._sources, key: source};
    notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }
}

/// One form: [schema] a guatiao schema, [form] the guatiao-intake form it is shown with (sections, a member's widget, placeholder,
/// unit and `visibleWhen`; empty to take the one the schema implies) and [values] what it starts with.
///
/// The key of each member's control is `form-field-<member>` (guatiao's), and `form-from-<member>` and `form-from-name-<member>` for
/// the choice of where a member marked `x-from-secret` comes from.
class DraftForm extends StatefulWidget {
  const DraftForm({
    super.key,
    this.draft,
    required this.schema,
    this.form = const {},
    this.values = const {},
    this.onChanged,
    this.choices = const {},
    this.notes = const {},
    this.unsetChoice = false,
    this.unsetWithDefault = false,
    this.onEnter,
    this.textPrefix,
    this.sources = const {},
    this.sourceChoices = const [],
    this.sourceNamePrefix = '',
    this.onSave,
    this.saveLabel,
  });

  /// What the form holds, for a caller that asks or fills it; it is the caller's to dispose. Null to have one of its own.
  final FormDraft? draft;
  final Map<String, Object?> schema, form;

  /// What the form starts with: a secret the host holds is the [secretPlaceholder].
  final Map<String, Object?> values;

  /// Told what the form holds, as [FormDraft.everything], at each change.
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

  /// What Enter in a one-line box does, for a form under a button of the caller's.
  final VoidCallback? onEnter;

  /// Where the app's own words for the members are looked up: `<textPrefix>.<member>` for a title and `<textPrefix>.<member>.help` for
  /// a description, each used in place of the schema's where the app has one.
  final String? textPrefix;

  /// Where each member marked `x-from-secret` comes from now, the entries that may give one, and what the name of a secret starts
  /// with when an entry is first chosen (`<prefix>_<member>`).
  final Map<String, SecretSource> sources;
  final List<SecretSourceChoice> sourceChoices;
  final String sourceNamePrefix;

  /// Gives the form its own Save button. It is given what was set (a secret left as it was is [secretPlaceholder], one taken out is
  /// absent) and where each member marked `x-from-secret` comes from, and answers why it could not save, or null.
  final Future<String?> Function(Map<String, Object?> settings, Map<String, SecretSource> from)? onSave;

  /// The word on that button.
  final String? saveLabel;

  @override
  State<DraftForm> createState() => _DraftFormState();
}

class _DraftFormState extends State<DraftForm> {
  final _own = FormDraft();
  FormDraft get _draft => widget.draft ?? _own;
  FormModel? _model;
  GuatiaoUnavailable? _unavailable;
  FormWords? _words;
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
      _draft
        .._nothingToAsk = true
        .._model = null
        .._problems = const {};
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

  Map<String, Object?> get _properties => schemaProperties(widget.schema);

  bool _fromSecretField(String key) {
    final field = _properties[key];
    return field is Map && field['x-from-secret'] == true;
  }

  void _make() {
    final byTheApp = {for (final key in _properties.keys) if (_fromSecretField(key)) key};
    try {
      final model = FormModel(
        // A member that comes from another secret is never typed here, so the form asks for none.
        schema: byTheApp.isEmpty ? widget.schema : {...widget.schema, 'required': [...schemaRequired(widget.schema).difference(byTheApp)]},
        form: widget.form.isEmpty ? null : widget.form,
        value: {for (final MapEntry(:key, :value) in widget.values.entries) if (!byTheApp.contains(key)) key: value},
        words: CanoaFormWords(AppText.of(context), textPrefix: widget.textPrefix, unsetOf: _unsetOf),
      );
      _words = model.words;
      model.addListener(_changed);
      _draft
        .._nothingToAsk = false
        .._model = model
        .._schema = widget.schema
        .._byTheApp = byTheApp
        .._sources = {...widget.sources}
        .._began = {...widget.sources}
        .._problems = const {};
      _model = model;
    } on StateError catch (error) {
      _unfit = error.message;
    } on ArgumentError catch (error) {
      _unfit = '${error.message}';
    }
  }

  void _changed() {
    final model = _model;
    if (model == null) return;
    final draft = _draft;
    draft._dropped = draft._dropped || draft._judged.entries.any((judged) => model.text(judged.key) != judged.value);
    // Caney gives the model its words once the form is drawn, which the person did not do.
    if (!identical(model.words, _words)) {
      _words = model.words;
      return;
    }
    widget.onChanged?.call(model.shownValue());
  }

  @override
  void dispose() {
    // A form drawn again for the same draft has already taken its place.
    if (identical(_draft._model, _model)) _draft._model = null;
    _model?.removeListener(_changed);
    _model?.dispose();
    _own.dispose();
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

  /// Whether the member is a list of texts that nothing offers, which is written a line at a time.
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
    final key = Key('form-field-${slot.path}');
    final Widget drawn;
    if (_linesOf(slot)) {
      drawn = _LinesField(key: key, slot: slot);
    } else if (widget.unsetChoice && !widget.unsetWithDefault && slot.schema.isBool && !slot.required && slot.schema.hasDefault) {
      drawn = _DefaultedSwitch(key: key, slot: slot);
    } else if (slot.schema.node['x-from-secret'] == true) {
      final member = slot.path;
      drawn = _SecretSourceField(
        key: Key('form-from-source-$member'),
        slot: slot,
        source: _draft.sources[member],
        choices: widget.sourceChoices,
        fallbackName: widget.sourceNamePrefix.isEmpty ? member : '${widget.sourceNamePrefix}_$member',
        onSource: (source) => _draft._source(member, source),
      );
    } else {
      drawn = standard;
    }
    // A form under a button of the caller's goes to the first thing wrong, as one saved by its own button does.
    return widget.onSave != null
        ? drawn
        : _Seen(wrong: _draft.problems.keys.firstOrNull == slot.path, child: drawn);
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
    final form = ListenableBuilder(
      listenable: _draft,
      builder: (context, _) {
        final save = widget.onSave;
        return CaneyForm(
          model: model,
          onSave: save == null
              ? null
              : (_) async {
                  final refused = await save(_draft.values(), _draft.given());
                  if (refused != null) return {'': refused};
                  _draft._began = _draft.sources;
                  return const {};
                },
          saveLabel: widget.saveLabel,
          ownChanged: () => !mapEquals(_draft.sources, _draft._began),
          fieldBuilder: _field,
          notes: {for (final MapEntry(:key, :value) in widget.notes.entries) if (!value.refused) key: value.text},
          problems: {
            ..._draft.problems,
            for (final MapEntry(:key, :value) in widget.notes.entries)
              if (value.refused) key: value.text,
          },
          unsetChoice: widget.unsetChoice,
          placeholder: secretPlaceholder,
          localPathPickers: FormPaths.of(context),
          choicesFor: widget.choices.isEmpty ? null : _choicesFor,
        );
      },
    );
    final enter = widget.onEnter;
    return enter == null ? form : _EnterDoes(onEnter: enter, child: form);
  }
}

/// Enter in a one-line box under [child] does [onEnter]: caney's form answers it only in a dialog of its own.
class _EnterDoes extends StatelessWidget {
  const _EnterDoes({required this.onEnter, required this.child});

  final VoidCallback onEnter;
  final Widget child;

  @override
  Widget build(BuildContext context) => Focus(
    canRequestFocus: false,
    skipTraversal: true,
    onKeyEvent: (_, event) {
      final enter = event.logicalKey == LogicalKeyboardKey.enter || event.logicalKey == LogicalKeyboardKey.numpadEnter;
      if (event is! KeyDownEvent || !enter) return KeyEventResult.ignored;
      final box = FocusManager.instance.primaryFocus?.context?.findAncestorWidgetOfExactType<EditableText>();
      if (box == null || box.maxLines != 1) return KeyEventResult.ignored;
      onEnter();
      return KeyEventResult.handled;
    },
    child: child,
  );
}

/// Scrolls [child] into view as it becomes the first thing [wrong], unless the person is in it: on a phone it is often under the fold.
class _Seen extends StatefulWidget {
  const _Seen({required this.wrong, required this.child});

  final bool wrong;
  final Widget child;

  @override
  State<_Seen> createState() => _SeenState();
}

class _SeenState extends State<_Seen> {
  final _node = FocusNode(canRequestFocus: false, skipTraversal: true);

  @override
  void initState() {
    super.initState();
    if (widget.wrong) _show();
  }

  @override
  void didUpdateWidget(_Seen old) {
    super.didUpdateWidget(old);
    if (widget.wrong && !old.wrong) _show();
  }

  @override
  void dispose() {
    _node.dispose();
    super.dispose();
  }

  void _show() => WidgetsBinding.instance.addPostFrameCallback((_) {
    if (mounted && !_node.hasFocus) unawaited(Scrollable.ensureVisible(context, alignment: 0.5, duration: const Duration(milliseconds: 150)));
  });

  @override
  Widget build(BuildContext context) => Focus(focusNode: _node, includeSemantics: false, child: widget.child);
}

/// What a field Canoa draws shows of its slot, as the form's own fields do.
InputDecoration _decoration(FormFieldSlot slot, {String? hint, String? suffix}) {
  final said = [FormProse.plain(slot.help), if (slot.note case final note?) FormProse.plain(note)].where((text) => text.isNotEmpty).join('\n');
  return InputDecoration(
    labelText: slot.required ? slot.model.words.requiredTitle(slot.title) : slot.title,
    helperText: said.isEmpty ? null : said,
    helperMaxLines: 6,
    errorText: slot.problem,
    errorMaxLines: 6,
    hintText: hint,
    suffixText: suffix,
  );
}

/// An optional boolean with a schema default, drawn as a switch showing the default.
class _DefaultedSwitch extends StatelessWidget {
  const _DefaultedSwitch({super.key, required this.slot});

  final FormFieldSlot slot;

  @override
  Widget build(BuildContext context) {
    final held = slot.value;
    final on = held is bool ? held : slot.schema.defaultValue == true;
    final editable = slot.enabled && !slot.schema.readOnly;
    final said = _decoration(slot);
    final title = Text(said.labelText!);
    final below = said.helperText == null && slot.problem == null
        ? null
        : Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            if (said.helperText case final help?) Text(help),
            if (slot.problem case final problem?) Text(problem, style: TextStyle(color: Theme.of(context).colorScheme.error)),
          ]);
    return Padding(
      padding: const EdgeInsets.only(bottom: 12),
      child: slot.widget == 'checkbox'
          ? CheckboxListTile(contentPadding: EdgeInsets.zero, title: title, subtitle: below, value: on, onChanged: editable ? (value) => slot.setValue(value == true) : null)
          : SwitchListTile(contentPadding: EdgeInsets.zero, title: title, subtitle: below, value: on, onChanged: editable ? slot.setValue : null),
    );
  }
}

/// A list of texts in one box, an entry to a line: a blank line is no entry and a line is kept without the space around it. Enter makes
/// the next line.
class _LinesField extends StatefulWidget {
  const _LinesField({super.key, required this.slot});

  final FormFieldSlot slot;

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
    return Padding(
      padding: const EdgeInsets.only(bottom: 12),
      child: TextField(
        controller: _text,
        enabled: slot.enabled,
        minLines: 1,
        maxLines: 4,
        keyboardType: TextInputType.multiline,
        decoration: _decoration(slot, hint: slot.hints.placeholder, suffix: slot.hints.unit),
        onChanged: (text) => slot.setValue([for (final line in text.split('\n')) if (line.trim().isNotEmpty) line.trim()]),
      ),
    );
  }
}

/// The choice of where a setting that is another secret comes from: not set, or an entry and the name of the secret there.
class _SecretSourceField extends StatefulWidget {
  const _SecretSourceField({super.key, required this.slot, required this.source, required this.choices, required this.fallbackName, required this.onSource});

  final FormFieldSlot slot;
  final String fallbackName;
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
    final member = widget.slot.path;
    final entries = [for (final choice in widget.choices) choice.entry];
    final source = widget.source;
    final chosen = source != null && entries.contains(source.entry) ? source.entry : null;
    return Padding(
      padding: const EdgeInsets.only(bottom: 12),
      child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
        InputDecorator(
          decoration: _decoration(widget.slot),
          child: DropdownButtonHideUnderline(
            child: DropdownButton<String?>(
              key: Key('form-from-$member'),
              isExpanded: true,
              isDense: true,
              value: chosen,
              hint: Text(text('form.from_not_set')),
              items: [
                DropdownMenuItem<String?>(value: null, child: Text(text('form.from_not_set'))),
                for (final choice in widget.choices) DropdownMenuItem<String?>(value: choice.entry, child: Text(choice.label)),
              ],
              onChanged: (entry) => widget.onSource(entry == null ? null : SecretSource(entry, _name.text.trim())),
            ),
          ),
        ),
        if (chosen != null)
          TextField(
            key: Key('form-from-name-$member'),
            controller: _name,
            decoration: InputDecoration(isDense: true, labelText: text('form.from_name'), helperText: text('form.from_name_help')),
            onChanged: (name) => widget.onSource(SecretSource(chosen, name.trim())),
          ),
      ]),
    );
  }
}
