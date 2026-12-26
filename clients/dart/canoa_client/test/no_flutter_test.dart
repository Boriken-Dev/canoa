// A program without Flutter uses this package, so nothing it imports, however far down, may need Flutter or `dart:ui`.
// Every file under `lib/` is followed through its `import`, `export` and `part` lines, every branch of a conditional one,
// into the packages the pub resolution names.
import 'dart:convert';
import 'dart:io';

import 'package:test/test.dart';

final _directive = RegExp(r'^\s*(?:import|export|part)\s+(?!of\b)([^;]*);', multiLine: true);
final _comment = RegExp(r'^\s*//.*$', multiLine: true);
// The literal a condition compares with is not an address.
final _compared = RegExp(r'''==\s*['"][^'"]*['"]''');
final _literal = RegExp(r'''['"]([^'"]+)['"]''');

/// Each package's `lib`, from `.dart_tool/package_config.json`.
Map<String, Uri> _packages() {
  final config = File('.dart_tool/package_config.json').absolute;
  final json = jsonDecode(config.readAsStringSync()) as Map<String, Object?>;
  Uri folder(String text) => Uri.parse(text.endsWith('/') ? text : '$text/');
  return {
    for (final each in (json['packages'] as List).cast<Map<String, Object?>>())
      each['name'] as String: config.uri.resolveUri(folder(each['rootUri'] as String)).resolveUri(folder((each['packageUri'] ?? 'lib/') as String)),
  };
}

/// One line for each address reached from [starts] that needs Flutter, with the file that names it.
List<String> flutterReached(Iterable<Uri> starts, Map<String, Uri> packages) {
  final found = <String>[];
  final seen = {...starts};
  final todo = [...starts];
  while (todo.isNotEmpty) {
    final file = todo.removeLast();
    final source = File.fromUri(file).readAsStringSync().replaceAll(_comment, '');
    for (final directive in _directive.allMatches(source)) {
      for (final match in _literal.allMatches(directive[1]!.replaceAll(_compared, ''))) {
        final address = match[1]!;
        final Uri next;
        if (address == 'dart:ui' || address == 'dart:ui_web') {
          found.add('$file imports $address');
          continue;
        } else if (address.startsWith('dart:')) {
          continue;
        } else if (address.startsWith('package:')) {
          final slash = address.indexOf('/');
          final name = address.substring('package:'.length, slash);
          final root = packages[name];
          // Flutter's own packages come with its SDK; a package the resolution does not name cannot be followed.
          if (name == 'flutter' || name.startsWith('flutter_') || root == null) {
            found.add('$file imports $address');
            continue;
          }
          next = root.resolve(address.substring(slash + 1));
        } else {
          next = file.resolve(address);
        }
        if (seen.add(next)) todo.add(next);
      }
    }
  }
  return found;
}

void main() {
  test('nothing the package imports reaches Flutter or dart:ui', () {
    final files = [
      for (final each in Directory('lib').absolute.listSync(recursive: true))
        if (each is File && each.path.endsWith('.dart')) each.uri,
    ];
    expect(files, isNotEmpty);
    expect(flutterReached(files, _packages()), isEmpty);
  });
}
