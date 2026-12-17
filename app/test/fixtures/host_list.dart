import 'package:toml/toml.dart';

/// A host's list as it is served at the brand's configuration file's name: a document in that file's format, the values first and
/// each entry a `[[entries]]` table.
String hostList(Map<String, Object?> list) => TomlDocument.fromMap(<String, dynamic>{
  for (final MapEntry(:key, :value) in list.entries) key: ?value,
}).toString();
