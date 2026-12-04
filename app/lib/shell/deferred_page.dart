import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../l10n/app_text.dart';

/// A page whose code the web build keeps out of the file the page starts with and fetches when the page is first opened.
///
/// [load] is the `loadLibrary` of the deferred import the page comes from and [build] makes the page, so the page's own
/// classes are named only through a deferred library's prefix. Where the code is not split (the desktop app, a test) the load
/// finishes at once. A load that takes under a moment draws nothing, so a page already in the browser's cache does not flash;
/// a slower one shows a spinner, and a failed one says so and offers to try again.
class DeferredPage extends StatefulWidget {
  const DeferredPage({super.key, required this.load, required this.build});

  final Future<void> Function() load;
  final Widget Function() build;

  @override
  State<DeferredPage> createState() => _DeferredPageState();
}

class _DeferredPageState extends State<DeferredPage> {
  static const _quiet = Duration(milliseconds: 250);

  bool _ready = false;
  bool _slow = false;
  Object? _failed;
  Timer? _timer;

  @override
  void initState() {
    super.initState();
    _start();
  }

  void _start() {
    _failed = null;
    _slow = false;
    _timer?.cancel();
    _timer = Timer(_quiet, () {
      if (mounted) setState(() => _slow = true);
    });
    widget.load().then<void>(
      (_) {
        _timer?.cancel();
        if (mounted) setState(() => _ready = true);
      },
      onError: (Object error) {
        _timer?.cancel();
        if (mounted) setState(() => _failed = error);
      },
    );
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    if (_ready) return widget.build();
    if (_failed != null) {
      return Center(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(context.t('page.load_failed')),
            const SizedBox(height: 8),
            TextButton(
              key: const Key('deferred-page-retry'),
              onPressed: () => setState(_start),
              child: Text(context.t('store.retry')),
            ),
          ],
        ),
      );
    }
    if (!_slow) return const SizedBox.expand();
    return const Center(child: SizedBox.square(key: Key('deferred-page-busy'), dimension: 24, child: CircularProgressIndicator(strokeWidth: 2)));
  }
}
