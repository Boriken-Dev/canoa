import 'dart:convert';
import 'dart:io';

import 'package:test/test.dart';

final _directive = RegExp(
  r'''^\s*(?:import|export)\s+['"]([^'"]+)['"]''',
  multiLine: true,
);

/// The names under `dependencies:` of a pubspec's text.
Iterable<String> _dependencies(String pubspec) sync* {
  var inside = false;
  for (final line in const LineSplitter().convert(pubspec)) {
    if (!line.startsWith(' ') && line.isNotEmpty) {
      inside = line.startsWith('dependencies:');
    } else if (inside) {
      final name = RegExp(r'^  ([a-z0-9_]+):').firstMatch(line)?[1];
      if (name != null) yield name;
    }
  }
}

void main() {
  test('nothing in the library reaches dart:ui', () {
    final files = Directory('lib')
        .listSync(recursive: true)
        .whereType<File>()
        .where((file) => file.path.endsWith('.dart'));
    expect(files, isNotEmpty);
    for (final file in files) {
      for (final match in _directive.allMatches(file.readAsStringSync())) {
        final uri = match[1]!;
        expect(uri, isNot('dart:ui'), reason: file.path);
        if (uri.startsWith('package:')) {
          final package = uri.substring(8).split('/').first;
          expect(
            [
              'caney_core',
              ..._dependencies(File('pubspec.yaml').readAsStringSync()),
            ],
            contains(package),
            reason: '${file.path} imports $uri',
          );
        }
      }
    }
  });

  test('no package it depends on, at any depth, is Flutter or needs it', () {
    final config = File('.dart_tool/package_config.json').absolute;
    final roots = {
      for (final package
          in (jsonDecode(config.readAsStringSync()) as Map)['packages'] as List)
        (package as Map)['name'] as String: config.uri.resolve(
          '${package['rootUri']}/',
        ),
    };
    final seen = <String>{};
    final open = [..._dependencies(File('pubspec.yaml').readAsStringSync())];
    expect(open, isNotEmpty);
    while (open.isNotEmpty) {
      final name = open.removeLast();
      if (!seen.add(name)) continue;
      expect(name, isNot(anyOf('flutter', 'sky_engine')));
      final pubspec = File.fromUri(
        roots[name]!.resolve('pubspec.yaml'),
      ).readAsStringSync();
      expect(pubspec, isNot(contains('sdk: flutter')), reason: name);
      open.addAll(_dependencies(pubspec));
    }
  });
}
