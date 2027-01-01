// About's Licences row opens Flutter's licence page, and the app's own file adds the host library's crates and the fonts to it.
import 'package:caney/licenses.dart' show addLicenses;
import 'package:canoa/l10n/app_text.dart';
import 'package:canoa/settings/overlay_sections.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

void main() {
  testWidgets('the file lists the crates of the host library and the fonts', (tester) async {
    addLicenses('assets/native_notices.txt');
    final names = (await tester.runAsync(() => LicenseRegistry.licenses.expand((entry) => entry.packages).toSet()))!;
    expect(names.where((name) => RegExp(r'^(tokio|rustls|serde)\b').hasMatch(name)), hasLength(greaterThanOrEqualTo(3)));
    expect(names, containsAll(['Roboto-LICENSE', 'SourceCodePro-LICENSE']));
  });

  testWidgets('About opens the licence page', (tester) async {
    await tester.pumpWidget(const MaterialApp(home: Scaffold(body: AboutSection(version: '1.2.3'))));
    expect(find.text(AppText.english('about.licences')), findsOneWidget);
    await tester.tap(find.byKey(const Key('about-licences-open')));
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    expect(find.byType(LicensePage), findsOneWidget);
    expect(find.text('1.2.3'), findsWidgets);
  });
}
