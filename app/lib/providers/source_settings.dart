/// The settings form of a source file the person is about to add, as the host reads it from the file without running it
/// (`providers/source_settings`): the JSON Schema the file declares, and what the policy in force says of the values entered so far.
library;

import '../desktop/host_control.dart';
import '../desktop/control_client.dart' show ControlFailed;
import '../forms/schema_fields.dart' show SchemaNote;
import '../l10n/app_text.dart';

/// What a rule of the policy says of one setting.
final class SourceSettingSaid {
  const SourceSettingSaid({required this.path, required this.text, required this.refused});

  /// The setting's path in the schema (`isolation`, `limits.memory`).
  final String path;

  /// The rule's words.
  final String text;

  /// Whether the rule refuses the source with this value, and does not only report it.
  final bool refused;
}

/// The schema a source file declares, and what the policy says of the values asked about.
final class SourceSettingsRead {
  const SourceSettingsRead(this.schema, this.said);

  final Map<String, Object?> schema;
  final List<SourceSettingSaid> said;

  static SourceSettingsRead? parse(Object? json) {
    if (json is! Map || json['schema'] is! Map) return null;
    return SourceSettingsRead((json['schema'] as Map).cast<String, Object?>(), [
      if (json['said'] is List)
        for (final row in json['said'] as List)
          if (row is Map && row['path'] is String && row['text'] is String)
            SourceSettingSaid(path: row['path'] as String, text: row['text'] as String, refused: row['refused'] == true),
    ]);
  }

  /// What the form draws under each of the file's top-level settings: a nested setting is said under the member that holds it.
  Map<String, SchemaNote> get notes {
    final out = <String, SchemaNote>{};
    for (final each in said) {
      final key = each.path.split('.').first;
      final held = out[key];
      out[key] = SchemaNote(held == null ? each.text : '${held.text}\n${each.text}', refused: each.refused || (held?.refused ?? false));
    }
    return out;
  }

  /// The first refusal the policy makes, or null.
  String? get refusal {
    for (final each in said) {
      if (each.refused) return each.text;
    }
    return null;
  }
}

/// Why a file's settings cannot be read: the host's words.
final class SourceSettingsFailed implements Exception {
  const SourceSettingsFailed(this.why);

  final String why;

  @override
  String toString() => why;
}

/// Asks the host for the form of the source file [file] and what the policy says of [settings]; throws [SourceSettingsFailed] with
/// the host's words when the file cannot be read as a source.
typedef ReadSourceSettings = Future<SourceSettingsRead> Function(String file, Map<String, Object?> settings);

/// [ReadSourceSettings] over the host's control channel.
ReadSourceSettings controlSourceSettings(HostControl control) => (file, settings) async {
  try {
    final client = await control.ready();
    final answer = await client.call('providers/source_settings', {'file': file, if (settings.isNotEmpty) 'settings': settings});
    final read = SourceSettingsRead.parse(answer);
    if (read == null) throw SourceSettingsFailed(AppText.current('hosting.source_settings_no_answer'));
    return read;
  } on ControlFailed catch (error) {
    throw SourceSettingsFailed(error.message);
  }
};
