import 'package:flutter_test/flutter_test.dart';

/// A browser test has no library to give: forms are tested on the VM.
const String guatiaoSkip = 'guatiao\'s library is a native file, and this test runs in a browser';

void giveGuatiaoLibrary() {}

void testForm(String description, Future<void> Function(WidgetTester tester) body, {Timeout? timeout}) =>
    test(description, () {}, skip: guatiaoSkip);
