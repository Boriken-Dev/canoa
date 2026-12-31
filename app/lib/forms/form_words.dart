import 'package:guatiao_flutter/guatiao_flutter.dart';

import '../l10n/app_text.dart';

/// The app's own words for a form's members: a title and help under [textPrefix] (`<prefix>.<member>` and
/// `<prefix>.<member>.help`), the schema's otherwise, and the name of a choice left unset. Every other word of a form is caney's.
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
}
