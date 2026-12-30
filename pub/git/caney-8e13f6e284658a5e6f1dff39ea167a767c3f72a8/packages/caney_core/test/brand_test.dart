import 'dart:io';

import 'package:caney_core/caney_core.dart';
import 'package:test/test.dart';

const _own = AppBrand(
  name: 'Acme Studio',
  shortName: 'Acme',
  accent: '#9A5B1E',
  accentOnDark: 0xD9A066,
);

/// The `dart` that runs this. Under `flutter test` that is flutter_tester, in `bin/cache/artifacts/engine/PLATFORM`, which takes
/// no `run` and never ends: then the one of the same Flutter.
String get _dart {
  final running = File(Platform.resolvedExecutable);
  if (!running.uri.pathSegments.last.startsWith('flutter_tester')) {
    return running.path;
  }
  final cache = running.parent.parent.parent.parent.uri;
  return cache
      .resolve('dart-sdk/bin/dart${Platform.isWindows ? '.exe' : ''}')
      .toFilePath();
}

Future<String> _built(List<String> definitions) async {
  final ran = await Process.run(_dart, [
    'run',
    for (final definition in definitions) '--define=$definition',
    'test/brand_of_build.dart',
  ]);
  expect(ran.exitCode, 0, reason: '${ran.stderr}');
  return (ran.stdout as String).trim().split('\n').last;
}

void main() {
  test('takes colours as #RRGGBB or integers, and gives them opaque', () {
    expect(_own.accent, 0xFF9A5B1E);
    expect(_own.accentOnDark, 0xFFD9A066);
  });

  test('has its name where no short one is given, one accent for both', () {
    const brand = AppBrand(name: 'Acme Studio', accent: '#112233');
    expect(brand.shortName, 'Acme Studio');
    expect(brand.accentOnDark, 0xFF112233);
    expect(const AppBrand(name: 'x').accent, isNull);
  });

  test('refuses what is not a colour', () {
    expect(
      () => const AppBrand(name: 'x', accent: 'red').accent,
      throwsArgumentError,
    );
    expect(
      () => const AppBrand(name: 'x', accent: 1.5).accent,
      throwsArgumentError,
    );
  });

  test('of a build with no definitions is the one given', () async {
    expect(
      await _built([]),
      'Acme Studio|Acme|ff9a5b1e|ffd9a066|mark|cli=acme,config_file=acme.cfg',
    );
  });

  test('of a build replaces single names by BRAND_NAMES', () async {
    expect(
      await _built([
        'BRAND_NAMES={"cli": "other", "unit": "other.service", "n": 3}',
      ]),
      endsWith('|cli=other,config_file=acme.cfg,unit=other.service'),
    );
    // The brand's own two are not the build's to set as names.
    expect(
      await _built(['BRAND_NAMES={"brand": "B", "short": "S", "cli": "c"}']),
      endsWith('|cli=c,config_file=acme.cfg'),
    );
    for (final junk in ['{cli: other}', '["cli"]', 'other']) {
      expect(
        await _built(['BRAND_NAMES=$junk']),
        endsWith('|cli=acme,config_file=acme.cfg'),
        reason: junk,
      );
    }
  }, timeout: const Timeout(Duration(minutes: 3)));

  test('of a build takes its definitions', () async {
    expect(
      await _built(['BRAND_NAME=Other Thing', 'BRAND_ACCENT=#010203']),
      startsWith('Other Thing|Other Thing|ff010203|ff010203|mark|'),
    );
    expect(
      await _built(['BRAND_SHORT_NAME=O', 'BRAND_ACCENT_ON_DARK=#040506']),
      startsWith('Acme Studio|O|ff9a5b1e|ff040506|mark|'),
    );
    expect(
      await _built(['BRAND_ACCENT=nonsense']),
      startsWith('Acme Studio|Acme|ff9a5b1e|ffd9a066|mark|'),
    );
  }, timeout: const Timeout(Duration(minutes: 3)));
}
