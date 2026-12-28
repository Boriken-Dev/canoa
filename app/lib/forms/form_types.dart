/// What a caller of a form holds besides the form: the values the host offers for a member, what it says under one, a setting that is
/// another secret, the text the host answers for a secret it holds, and the reading of a schema's members that a caller needs before
/// it draws one.
library;

import 'dart:typed_data';

Map<String, Object?> _map(Object? value) => value is Map ? value.cast<String, Object?>() : const {};

/// The members of [schema], by name.
Map<String, Object?> schemaProperties(Map<String, Object?> schema) => _map(schema['properties']);

/// The names [schema] says a value must have.
Set<String> schemaRequired(Map<String, Object?> schema) => {if (schema['required'] is List) for (final each in schema['required'] as List) if (each is String) each};

/// What the host answers for a secret that is set, and what a form sends back for one it leaves as it was (the same text as
/// `canoa::settings_section::SECRET_PLACEHOLDER`). A secret typed over it is replaced, one taken out of the values is forgotten.
const secretPlaceholder = '[redacted]';

/// Whether [form], or a form nested in it, gives any member the widget hint [widget].
bool formHasWidget(Map<String, Object?> form, String widget) {
  for (final hints in _map(form['fields']).values) {
    final each = _map(hints);
    if (each['widget'] == widget || formHasWidget(_map(each['form']), widget)) return true;
  }
  return false;
}

/// One of the values a member with a widget hint may be given, offered by whoever knows them (the host).
class SchemaChoice {
  const SchemaChoice({required this.value, required this.label, this.detail});

  /// What is kept.
  final String value;

  /// What the person reads as the choice.
  final String label;

  /// A second line under the label in the open list.
  final String? detail;
}

/// What is said under a member of a form besides its own description: a rule of the person's policy that reports its value, or
/// refuses it.
class SchemaNote {
  const SchemaNote(this.text, {this.refused = false});

  final String text;

  /// Whether the rule refuses the value, and does not only report it.
  final bool refused;
}

/// A setting that is another secret: the entry that gives it and the secret's name there. A member its schema marks `x-from-secret` is
/// drawn as a choice of this, since such a setting is never typed into the form or written down.
final class SecretSource {
  const SecretSource(this.entry, this.name);

  final String entry, name;

  @override
  bool operator ==(Object other) => other is SecretSource && other.entry == entry && other.name == name;

  @override
  int get hashCode => Object.hash(entry, name);
}

/// An entry that can give a secret to a setting, as the form names it to the person.
final class SecretSourceChoice {
  const SecretSourceChoice(this.entry, this.label);

  final String entry, label;
}

bool _isSecret(Map<String, Object?> field) => field['writeOnly'] == true || field['x-sensitive'] == true;

/// Whether [row], one entry of a list of objects, holds nothing the person gave: every member is unset, empty, or what its default says.
bool _blankRow(Map<String, Object?> entry, Map<String, Object?> row) {
  final properties = schemaProperties(entry);
  for (final MapEntry(:key, :value) in row.entries) {
    if (value == null || (value is String && value.trim().isEmpty)) continue;
    if (value == _map(properties[key])['default']) continue;
    return false;
  }
  return true;
}

/// Whether the member at [path] (`rows[1].name`) lies in a row of a list of objects that holds nothing the person gave: such a row is not an
/// entry, so what it lacks is not a problem.
bool inBlankRow(Map<String, Object?> schema, Map<String, Object?> values, String path) {
  final at = RegExp(r'^([^\[.]+)\[(\d+)\]').firstMatch(path);
  if (at == null) return false;
  final key = at.group(1)!;
  final entry = _map(_map(schemaProperties(schema)[key])['items']);
  final rows = values[key];
  final index = int.parse(at.group(2)!);
  if (rows is! List || index >= rows.length || rows[index] is! Map) return false;
  final row = (rows[index] as Map).cast<String, Object?>();
  if (_blankRow(entry, row)) return true;
  final rest = path.substring(at.end);
  return rest.startsWith('.') && inBlankRow(entry, row, rest.substring(1));
}

/// What a row a person adds to a list of objects begins with: each member's default, so that what is shown chosen is what is kept. A row
/// the form started with is kept as it was given.
Map<String, Object?> newRow(Map<String, Object?> entry) => {
  for (final MapEntry(:key, value: spec) in schemaProperties(entry).entries)
    if (_map(spec)['default'] != null) key: _map(spec)['default'],
};

/// What a form sends of [values] when it is kept: the members the schema declares that hold something (an empty text is nothing, a
/// secret excepted), and of a list of objects the rows that hold something the person gave, each the same way. A member nobody declared
/// is left out, and so is a null at any depth: the form writes one for a required member that may be null, and a setting holds none.
Map<String, Object?> keptValues(Map<String, Object?> schema, Map<String, Object?> values) {
  final out = <String, Object?>{};
  for (final MapEntry(:key, value: spec) in schemaProperties(schema).entries) {
    final held = values[key];
    final field = _map(spec);
    if (held == null || (held is String && held.isEmpty && !_isSecret(field))) continue;
    final items = _map(field['items']);
    final isRows = field['type'] == 'array' && items['properties'] is Map;
    if (isRows && held is List) {
      final rows = [
        for (final row in held)
          if (row is Map && !_blankRow(items, row.cast<String, Object?>())) keptValues(items, row.cast<String, Object?>()),
      ];
      if (rows.isNotEmpty) out[key] = rows;
      continue;
    }
    out[key] = _withoutNulls(held);
  }
  return out;
}

Object? _withoutNulls(Object? value) => switch (value) {
  Map() => {for (final MapEntry(:key, value: held) in value.entries) if (held != null) key as String: _withoutNulls(held)},
  List() when value is! TypedData => [for (final item in value) if (item != null) _withoutNulls(item)],
  _ => value,
};
