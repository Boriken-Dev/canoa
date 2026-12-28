import 'package:caney/windows.dart' show quitApp;
import 'package:material_ui/material_ui.dart';

import '../brand.dart';
import '../l10n/app_text.dart';
import '../theme/look.dart';

/// What a start shows when another has the configuration and does not answer. It opens nothing else: two apps on one
/// configuration would each write it.
class AlreadyRunningApp extends StatelessWidget {
  const AlreadyRunningApp({super.key});

  @override
  Widget build(BuildContext context) => MaterialApp(
    title: Brand.name,
    debugShowCheckedModeBanner: false,
    // The default look in the dark, as an app with nothing chosen: the configuration is the running one's, and is not read.
    theme: canoaLook.theme(Brightness.dark),
    builder: (context, child) => AppTextHost(language: null, child: child!),
    home: Builder(
      builder: (context) => Scaffold(
        body: Center(
          child: Padding(
            padding: const EdgeInsets.all(24),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                Text(AppText.of(context)('start.unanswered'), textAlign: TextAlign.center),
                const SizedBox(height: 16),
                FilledButton(autofocus: true, onPressed: quitApp, child: Text(AppText.of(context)('start.close'))),
              ],
            ),
          ),
        ),
      ),
    ),
  );
}
