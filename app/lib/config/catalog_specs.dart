/// One shape for the catalogs of every Store type in canoa.cfg: `[store.<type>.catalogs.<label>]`. A label's value is a source (a
/// bare string: a URI or a path), or a table with a `source` and the `generator` that makes the catalog from it and what the
/// generator's form asked for, or `false`, which takes a default catalog away. Which generators exist, and what each one's form
/// asks for, is the host's to say.
library;

import '../brand.dart';

/// One catalog of a Store type, as canoa.cfg has it.
final class CatalogSpec {
  /// A catalog the `catalog_generator` [generator] makes from [fields], whose `source` is the URI it reads; with no generator
  /// the `source` is the catalog itself.
  const CatalogSpec(this.generator, [this.fields = const {}]);

  /// A catalog the `catalog_generator` [generator] makes from [fields], whose `source` is the URI it reads.
  const CatalogSpec.generated(String this.generator, [this.fields = const {}]);

  /// A source that is the catalog itself.
  CatalogSpec.read(String source) : this(null, {'source': source});

  /// Reads one label's value. Throws [FormatException] saying what is wrong, naming [where].
  factory CatalogSpec.parse(String where, Object? raw) {
    switch (raw) {
      case final String source when source.isNotEmpty:
        return CatalogSpec.read(source);
      case final Map<dynamic, dynamic> table:
        final generator = table['generator'];
        if (generator != null && (generator is! String || generator.isEmpty)) throw FormatException('${Brand.configFile}: $where.generator is the id of a catalog generator');
        final fields = {
          for (final MapEntry(:key, :value) in table.entries)
            if (key != 'generator') '$key': value,
        };
        return CatalogSpec(generator as String?, fields);
      default:
        throw FormatException('${Brand.configFile}: $where is a source, a table naming a generator and its fields, or false');
    }
  }

  /// The id of the `catalog_generator` that makes it from its source, or null.
  final String? generator;

  /// What the form holds, by field name, `source` among them.
  final Map<String, Object?> fields;

  /// Whether the source is the catalog itself: no generator makes it from something.
  bool get isDocument => generator == null;

  /// The `source` field, a URI or a path, or null.
  String? get source => fields['source'] is String ? fields['source']! as String : null;

  /// What canoa.cfg holds: the bare source for a document with nothing else, else a table.
  Object toRaw() => generator != null
      ? {'generator': generator, ...fields}
      : fields.length == 1 && source != null
      ? source!
      : {...fields};

  @override
  bool operator ==(Object other) => other is CatalogSpec && other.generator == generator && _same(other.fields, fields);

  @override
  int get hashCode => Object.hash(generator, fields.length);

  static bool _same(Object? a, Object? b) {
    if (a is Map && b is Map) return a.length == b.length && a.keys.every((key) => b.containsKey(key) && _same(a[key], b[key]));
    if (a is List && b is List) return a.length == b.length && [for (var i = 0; i < a.length; i++) _same(a[i], b[i])].every((same) => same);
    return a == b;
  }

  @override
  String toString() => generator != null ? '${source ?? ''} by $generator' : source ?? '$fields';
}
