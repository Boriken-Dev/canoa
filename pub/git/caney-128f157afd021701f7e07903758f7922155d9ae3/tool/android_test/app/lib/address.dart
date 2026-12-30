// An app opened at an address, over ScreenAddress: Back from a channel goes to the list, one more leaves the app.
// Started with drive.sh's `link:caneycheck://app/channel/3`; what is shown is logged.
import 'package:caney/caney.dart';
import 'package:material_ui/material_ui.dart';

/// Whether the app was started by a link of this page's.
bool startedAtChannel() =>
    Uri.parse(WidgetsBinding.instance.platformDispatcher.defaultRouteName).path
        .startsWith('/channel');

class AddressApp extends StatefulWidget {
  const AddressApp({super.key});

  @override
  State<AddressApp> createState() => _AddressAppState();
}

class _AddressAppState extends State<AddressApp> {
  final _channel = ValueNotifier<String?>(null);

  late final _address = ScreenAddress(
    home: (context) => ValueListenableBuilder(
      valueListenable: _channel,
      builder: (context, channel, _) => PopScope(
        canPop: channel == null,
        onPopInvokedWithResult: (popped, _) {
          debugPrint('lab address back: popped $popped');
          if (!popped) _channel.value = null;
        },
        child: Scaffold(
          appBar: AppBar(
            title: Text(channel == null ? 'Channels' : 'Channel $channel'),
          ),
          body: channel == null
              ? ListView(
                  children: [
                    for (var i = 1; i < 6; i++)
                      ListTile(
                        autofocus: i == 1,
                        title: Text('Channel $i'),
                        onTap: () => _channel.value = '$i',
                      ),
                  ],
                )
              : Center(
                  child: FilledButton(
                    autofocus: true,
                    onPressed: () => showShellDialog<void>(
                      context,
                      builder: (context) => ShellDialog(
                        title: 'About channel $channel',
                        body: const Text('Back closes this first.'),
                        actions: [
                          FilledButton(
                            onPressed: () => Navigator.of(context).pop(),
                            child: const Text('Close'),
                          ),
                        ],
                      ),
                    ),
                    child: const Text('About'),
                  ),
                ),
        ),
      ),
    ),
    changes: _channel,
    shown: () => switch (_channel.value) {
      null => Uri(path: '/'),
      final id => Uri(path: '/channel/$id'),
    },
    show: (uri) {
      debugPrint('lab address show: $uri');
      _channel.value = switch (uri.pathSegments) {
        ['channel', final id] when id.isNotEmpty => id,
        _ => null,
      };
    },
  );

  @override
  void initState() {
    super.initState();
    _channel.addListener(
      () => debugPrint('lab address at: ${_channel.value ?? 'list'}'),
    );
  }

  @override
  void dispose() {
    _address.dispose();
    _channel.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => MaterialApp.router(
    debugShowCheckedModeBanner: false,
    theme: ThemeData.dark(),
    routerConfig: _address.config,
    builder: (context, child) =>
        ShellReachScope(reach: const ShellReach.television(), child: child!),
  );
}
