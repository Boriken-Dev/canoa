// Run by brand_test.dart with `--define`s, which a test's own process cannot be given.
import 'dart:io';

import 'package:caney_core/caney_core.dart';

void main() {
  final brand = AppBrand.ofBuild(
    or: const AppBrand(
      name: 'Acme Studio',
      shortName: 'Acme',
      accent: '#9A5B1E',
      accentOnDark: '#D9A066',
      mark: 'mark',
      names: {'cli': 'acme', 'config_file': 'acme.cfg'},
    ),
  );
  final names = [
    for (final MapEntry(:key, :value) in brand.names.entries) '$key=$value',
  ];
  stdout.writeln(
    '${brand.name}|${brand.shortName}|${brand.accent!.toRadixString(16)}|'
    '${brand.accentOnDark!.toRadixString(16)}|${brand.mark}|${names.join(',')}',
  );
}
