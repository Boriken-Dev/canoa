import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

/// The addresses the app asks to open, as caney's `openLink` hands them to the platform under `flutter test`: there it is
/// url_launcher's default channel, which this answers with [taken] (yes by default) until the test ends.
List<Uri> catchOpenedLinks({bool Function()? taken}) {
  final opened = <Uri>[];
  const channel = MethodChannel('plugins.flutter.io/url_launcher');
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  messenger.setMockMethodCallHandler(channel, (call) async {
    if (call.method != 'launch') return null;
    opened.add(Uri.parse((call.arguments as Map)['url'] as String));
    return taken?.call() ?? true;
  });
  addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
  return opened;
}
