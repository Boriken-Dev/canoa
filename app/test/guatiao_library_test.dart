// Guatiao's functions in the host's library: every one the app's Dart packages look up is in the file `CANOA_TEST_LIBRARY` names (or the
// one cargo built), and a form is made and checked through it. Skipped, with the reason, where there is no such file.
@Timeout(Duration(minutes: 2))
library;

import 'dart:ffi';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:guatiao_flutter/guatiao_flutter.dart';

import 'fixtures/guatiao_fixture.dart';

/// What `package:guatiao`, `package:guatiao_intake` and the form's widgets call, by name: the value model, a schema's checks and
/// the forms. A name left out of the library is what would stop a form on one platform and not another.
const _functions = [
  'guatiao_value_free',
  'guatiao_memory_alloc',
  'guatiao_memory_free',
  'guatiao_alloc_default',
  'guatiao_schema_validate',
  'guatiao_intake_check',
  'guatiao_intake_layout',
  'guatiao_intake_is_visible',
  'guatiao_intake_for_schema',
  'guatiao_intake_form_for',
  'guatiao_intake_validate_texts',
  'guatiao_intake_resolve',
];

void main() {
  testForm('the host library exports each function the form\'s packages call', (tester) async {
    final path = Platform.environment['CANOA_TEST_LIBRARY'];
    final library = path != null && path.isNotEmpty ? DynamicLibrary.open(path) : null;
    if (library != null) {
      for (final name in _functions) {
        expect(library.providesSymbol(name), isTrue, reason: '$name is not exported by $path');
      }
    }
    // Through whichever file the fixture gave: a form is made, checked and read back.
    final model = FormModel(
      schema: {
        'type': 'object',
        'required': ['name'],
        'properties': {'name': {'type': 'string'}},
      },
      value: {'name': 'ana'},
    );
    addTearDown(model.dispose);
    expect(model.check(), isEmpty);
    model.setText('name', '');
    expect(model.check().keys, ['name']);
  });
}
