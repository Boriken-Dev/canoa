// The app's list of tables whose entries a higher layer replaces whole (`configEntryPaths`) matches the host's (`ENTRIES` in
// crates/canoa-host/src/config/layers.rs), checked against the fixture written by `the_apps_entry_paths_fixture_is_the_hosts_list`.
import 'dart:convert';
import 'dart:io';

import 'package:canoa/config/config_layers.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('configEntryPaths matches the host fixture', () {
    final raw = jsonDecode(File('test/fixtures/config_entry_paths.json').readAsStringSync()) as List<Object?>;
    final hostEntries = [
      for (final path in raw) [for (final part in path! as List<Object?>) part! as String],
    ];
    expect(configEntryPaths, hostEntries);
  });

  test('a higher layer replaces host extensions, account_providers, pools, environments and telemetry exporters whole', () {
    final below = <String, dynamic>{
      'host': <String, dynamic>{
        'extensions': <String, dynamic>{'ext1': <String, dynamic>{'library': 'a.dll', 'pin': 'sha256:aa'}},
        'account_providers': <String, dynamic>{'p1': <String, dynamic>{'settings': <String, dynamic>{'a': 1}, 'old': true}},
        'pools': <String, dynamic>{'pool1': <String, dynamic>{'standard': 'openai-api', 'accounts': ['a']}},
        'environments': <String, dynamic>{'ssh1': <String, dynamic>{'kind': 'ssh', 'settings': <String, dynamic>{'host': 'a'}}},
        'telemetry': <String, dynamic>{
          'exporters': <String, dynamic>{'otlp': <String, dynamic>{'provider': 'otlp', 'queue': 100}},
        },
      },
    };
    final above = <String, dynamic>{
      'host': <String, dynamic>{
        'extensions': <String, dynamic>{'ext1': <String, dynamic>{'source': 'b.js'}},
        'account_providers': <String, dynamic>{'p1': <String, dynamic>{'settings': <String, dynamic>{'b': 2}}},
        'pools': <String, dynamic>{'pool1': <String, dynamic>{'accounts': ['b']}},
        'environments': <String, dynamic>{'ssh1': <String, dynamic>{'kind': 'bohio'}},
        'telemetry': <String, dynamic>{
          'exporters': <String, dynamic>{'otlp': <String, dynamic>{'provider': 'file'}},
        },
      },
    };
    final merged = mergeConfig(below, above);
    final host = merged['host'] as Map<String, dynamic>;
    expect((host['extensions'] as Map)['ext1'], {'source': 'b.js'});
    expect((host['account_providers'] as Map)['p1'], {'settings': {'b': 2}});
    expect((host['pools'] as Map)['pool1'], {'accounts': ['b']});
    expect((host['environments'] as Map)['ssh1'], {'kind': 'bohio'});
    expect(((host['telemetry'] as Map)['exporters'] as Map)['otlp'], {'provider': 'file'});
  });
}
