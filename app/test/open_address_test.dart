// An address the system will not open is shown, and said not to have been opened, in both languages: one with a user name before its
// host, where it would lead somewhere other than it reads.
@TestOn('vm')
library;

import 'package:caney/appearance.dart' show AppWordsScope;
import 'package:caney/shell.dart' show ShellNotices, ShellNoticesScope;
import 'package:canoa/l10n/app_text.dart';
import 'package:canoa/open_address.dart';
import 'package:canoa/store/links.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

Future<ShellNotices> _show(WidgetTester tester, Widget child, {String language = 'en'}) async {
  final notices = ShellNotices();
  addTearDown(notices.dispose);
  await tester.pumpWidget(
    MaterialApp(
      home: AppWordsScope(
        words: AppText(language: language),
        child: ShellNoticesScope(notices: notices, child: Scaffold(body: child)),
      ),
    ),
  );
  return notices;
}

void main() {
  final tricky = Uri.parse('https://bank.example@elsewhere.test/login');

  for (final (language, said) in [
    ('en', 'This address was not opened: https://bank.example@elsewhere.test/login'),
    ('es', 'No se abrió esta dirección: https://bank.example@elsewhere.test/login'),
  ]) {
    testWidgets('an address with a user name is shown, not opened, in $language', (tester) async {
      late BuildContext inside;
      final notices = await _show(tester, Builder(builder: (context) => TextButton(onPressed: () => inside = context, child: const Text('go'))), language: language);
      await tester.tap(find.text('go'));
      expect(await tester.runAsync(() => openAddress(inside, tricky)), isFalse);
      await tester.pump();
      expect(notices.current?.text, said);
    });

    testWidgets('a link field that cannot be opened says so with its address in $language', (tester) async {
      final notices = await _show(tester, LinkField(label: 'Home', uri: tricky, shown: 'bank.example'), language: language);
      await tester.tap(find.textContaining('bank.example'));
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 50)));
      await tester.pump();
      expect(notices.current?.text, said);
    });
  }
}
