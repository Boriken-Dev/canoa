import 'dart:async';

import 'package:flutter/foundation.dart' show ValueListenable, ValueNotifier;
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';

import '../acp/served_host.dart';
import '../brand.dart';
import '../l10n/app_text.dart';
import '../theme/look.dart';
import 'served_app.dart';

/// What the page says while the host that serves it is not there.
enum HostStartPhase { starting, failed }

/// The page's first screen while its host starts, and when it did not come up: one line, and Try again on the failure.
class HostStartApp extends StatelessWidget {
  const HostStartApp({super.key, required this.phase, required this.onRetry});

  final ValueListenable<HostStartPhase> phase;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) => MaterialApp(
    title: Brand.name,
    debugShowCheckedModeBanner: false,
    theme: themeFor(LookId.canoa, Brightness.light),
    darkTheme: themeFor(LookId.canoa, Brightness.dark),
    themeMode: ThemeMode.system,
    builder: (context, child) => AppTextHost(language: null, child: child ?? const SizedBox.shrink()),
    home: Scaffold(
      body: Center(
        child: ValueListenableBuilder<HostStartPhase>(
          valueListenable: phase,
          builder: (context, value, _) => Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Semantics(
                liveRegion: true,
                child: Text(context.t(value == HostStartPhase.starting ? 'host_start.starting' : 'host_start.failed')),
              ),
              const SizedBox(height: 16),
              if (value == HostStartPhase.starting)
                const SizedBox.square(dimension: 24, child: CircularProgressIndicator(strokeWidth: 2))
              else
                FilledButton(onPressed: onRetry, child: Text(context.t('host_start.retry'))),
            ],
          ),
        ),
      ),
    ),
  );
}

/// [ServedApp.discover] for the page's first load: while the host is starting [show] is given the screen that says so, and when it
/// did not come up within [wait] the same screen offers Try again, which asks again. Anything else is [ServedApp.discover]'s answer.
///
/// A portal holds the first request until the host it starts is up, so the screen is shown too once nothing answered for [quiet].
Future<ServedApp?> discoverServedStarting({
  required void Function(Widget screen) show,
  void Function(Uri login)? signedOut,
  Uri? base,
  http.Client? client,
  HostWait? wait,
  Duration quiet = const Duration(milliseconds: 1500),
}) async {
  final phase = ValueNotifier(HostStartPhase.starting);
  Completer<void>? retrying;
  var shown = false;
  void showOnce() {
    if (shown) return;
    shown = true;
    show(HostStartApp(phase: phase, onRetry: () => retrying?.complete()));
  }

  final inPage = wait?.retriesFetch;
  final every = wait?.every ?? const Duration(seconds: 2);
  final upTo = wait?.upTo ?? const Duration(seconds: 90);
  for (;;) {
    phase.value = HostStartPhase.starting;
    final waiting = Timer(quiet, showOnce);
    try {
      return await ServedApp.discover(
        base: base,
        client: client,
        signedOut: signedOut,
        wait: HostWait(every: every, upTo: upTo, inPage: inPage, starting: showOnce),
      );
    } on HostNotStarted {
      phase.value = HostStartPhase.failed;
      showOnce();
      final again = Completer<void>();
      retrying = again;
      await again.future;
    } finally {
      waiting.cancel();
    }
  }
}
