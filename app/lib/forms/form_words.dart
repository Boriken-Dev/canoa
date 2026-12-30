import 'package:guatiao_flutter/guatiao_flutter.dart';

import '../l10n/app_text.dart';

/// Every text guatiao's form draws or answers, in the app's own language: each is the app's text `form.<name>`, and a field's own
/// title and help are the app's when it has them under [textPrefix] (`<prefix>.<member>` and `<prefix>.<member>.help`), the schema's
/// otherwise.
///
/// What the library refuses a value for ([invalid]) is worded here from the limits the member declares; the library's own sentence,
/// which is in English, is shown when it names an entry or a member.
final class CanoaFormWords extends FormWords {
  const CanoaFormWords(this.text, {this.textPrefix, this.unsetOf});

  final AppText text;

  /// Where the app's own words for the members are looked up, or null for the schema's.
  final String? textPrefix;

  /// What the member at a path is called while it is not set, where that means something of its own ("as its command says").
  final String? Function(String path)? unsetOf;

  @override
  FieldText? textOf(String path, String fieldPath, FieldSchema field) {
    final prefix = textPrefix;
    // A member of an entry is looked up without the entry's position or key; an entry itself has no words of its own.
    final name = path.endsWith(']') ? path : fieldPath;
    final title = prefix == null ? null : text.maybe('$prefix.$name');
    final help = prefix == null ? null : text.maybe('$prefix.$name.help');
    final unset = unsetOf?.call(path);
    return title == null && help == null && unset == null ? null : FieldText(title: title, help: help, unset: unset);
  }

  @override
  String requiredTitle(String title) => text('form.required', {'title': title});
  @override
  String defaultIs(String shown) => text('form.default_is', {'shown': shown});
  @override
  String get switchedOn => text('form.on');
  @override
  String get switchedOff => text('form.off');
  @override
  String several(List<String> values) => values.join(', ');
  @override
  String get notSet => text('form.not_set');
  @override
  String get trueChoice => text('form.yes');
  @override
  String get falseChoice => text('form.no');
  @override
  String notOffered(String label) => text('form.not_offered', {'label': label});
  @override
  String get none => text('form.none');
  @override
  String get byDefault => text('form.by_default');
  @override
  String get custom => text('form.custom');
  @override
  String get moreSettings => text('form.more_settings');
  @override
  String get secretHeld => text('form.secret_held');
  @override
  String get reveal => text('form.reveal');
  @override
  String get conceal => text('form.conceal');
  @override
  String get copy => text('form.copy');
  @override
  String get clearSecret => text('form.clear_secret');
  @override
  String get keepSecret => text('form.keep_secret');
  @override
  String again(String title) => text('form.again', {'title': title});
  @override
  String get notRepeated => text('form.not_repeated');
  @override
  String get chooseFile => text('form.choose_file');
  @override
  String get chooseNewFile => text('form.choose_new_file');
  @override
  String get chooseFolder => text('form.choose_folder');
  @override
  String get empty => text('form.empty');
  @override
  String get held => text('form.held');
  @override
  String bytes(int count) => text('form.bytes', {'count': number(count)});
  @override
  String get choose => text('form.choose');
  @override
  String get save => text('form.save');
  @override
  String get clear => text('form.clear');
  @override
  String get edit => text('form.edit');
  @override
  String get view => text('form.view');
  @override
  String get close => text('form.close');
  @override
  String entry(String title, int position) => text('form.entry', {'title': title, 'position': position});
  @override
  String addTo(String title) => text('form.add_to', {'title': title});
  @override
  String get add => text('form.add');
  @override
  String remove(String what) => text('form.remove', {'what': what});
  @override
  String removeEntry(int position) => text('form.remove_entry', {'position': position});
  @override
  String moveUp(String what) => text('form.move_up', {'what': what});
  @override
  String moveDown(String what) => text('form.move_down', {'what': what});
  @override
  String newKey(String title) => text('form.new_key', {'title': title});
  @override
  String valueOf(String key) => text('form.value_of', {'key': key});
  @override
  String get notBoolean => text('form.not_boolean');
  @override
  String get notWhole => text('form.not_whole');
  @override
  String get notNumber => text('form.not_number');
  @override
  String get notBase64 => text('form.not_base64');
  @override
  String needed(FieldSchema field) => text('form.needed');
  @override
  String keyTaken(String key) => text('form.key_taken', {'key': key});
  @override
  String invalid(FieldSchema field, FormRefusal refusal) {
    // The refusal is of an entry or a member in the field, which only the library's sentence names.
    final expected = refusal.expected;
    if (expected == null || expected.isEmpty) return refusal.message;
    if (refusal.keyword case final keyword?) {
      final broken = refusal.limit == null ? null : _broken(keyword, refusal.limit!);
      return broken ?? text('form.expects', {'expected': expected});
    }
    return _limits(field) ?? text('form.expects', {'expected': expected});
  }

  /// The one limit [keyword] broke, when this words has a phrasing for it.
  String? _broken(String keyword, Object limit) => switch (keyword) {
    'minLength' => text('form.length.least', {'min': limit}),
    'maxLength' => text('form.length.most', {'max': limit}),
    'minimum' => text('form.number.least', {'min': limit}),
    'maximum' => text('form.number.most', {'max': limit}),
    'exclusiveMinimum' => text('form.number.greater', {'min': limit}),
    'exclusiveMaximum' => text('form.number.less', {'max': limit}),
    'multipleOf' => text('form.number.multiple', {'factor': limit}),
    'minItems' => text('form.entries.least', {'min': limit}),
    'maxItems' => text('form.entries.most', {'max': limit}),
    _ => null,
  };

  /// The limits [field] declares, all of them, since the library does not say which was broken; null when it declares none this words.
  String? _limits(FieldSchema field) {
    final node = field.node;
    String? range(String kind, Object? least, Object? most) => switch ((least, most)) {
      (final num min, final num max) => text('form.$kind.between', {'min': min, 'max': max}),
      (final num min, _) => text('form.$kind.least', {'min': min}),
      (_, final num max) => text('form.$kind.most', {'max': max}),
      _ => null,
    };
    return range('length', node['minLength'], node['maxLength']) ??
        range('number', node['minimum'], node['maximum']) ??
        range('entries', node['minItems'], node['maxItems']);
  }
}
