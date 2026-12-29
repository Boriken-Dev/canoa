// The environment every test file starts with (flutter_test_config.dart), as a host run in the test's process reads it: no
// credential of the person's is read and nothing says who the session running the tests is.
@TestOn('vm')
library;

import 'package:flutter_test/flutter_test.dart';

import 'fixtures/own_environment.dart';

void main() {
  test('a host run in a test keeps credentials in memory and is told nothing of the session that runs it', () {
    final variables = ownVariables();
    expect(variables['CANOA_CREDENTIAL_STORE'], 'memory');
    expect(variables.keys.where(notForATest), isEmpty);
  });
}
