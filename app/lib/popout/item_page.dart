import 'dart:async';

import 'package:coqui_acp_chat/experimental.dart' show ChatViewLink;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' as chat;
import 'package:material_ui/material_ui.dart';

import '../brand.dart';
import '../l10n/app_text.dart';
import '../surfaces/files_surface.dart';
import '../shell/deferred_page.dart';
import '../surfaces/terminal_kit.dart' deferred as terminal_kit;
import '../theme/look.dart';
import 'item_files.dart';
import 'platform.dart' as platform;
import 'popout_launch.dart';
import 'popout_window.dart' show PopoutItem;

/// Runs this process as a window for a file or a terminal: the page that opened it holds the host connection and the shells, and
/// this window draws what that page serves over the link.
Future<void> runItemPopout(PopoutLaunch launch, {ChatViewLink? link}) async {
  WidgetsFlutterBinding.ensureInitialized();
  await platform.preparePopoutWindow(launch);
  runApp(ItemPopoutApp(launch: launch, link: link ?? await platform.connectPopout(launch)));
}

/// The app of a window for one item: Canoa's look around a file's viewer or a terminal.
class ItemPopoutApp extends StatelessWidget {
  const ItemPopoutApp({super.key, required this.launch, required this.link});

  final PopoutLaunch launch;

  /// The window's end of the link to the page that serves the item.
  final ChatViewLink link;

  @override
  Widget build(BuildContext context) {
    final look = LookId.named(launch.look) ?? LookId.canoa;
    final density = chat.ChatDensity.named(launch.density) ?? chat.ChatDensity.normal;
    final item = launch.item!;
    final language = item.args['lang'];
    return MaterialApp(
      title: '${launch.title} - ${Brand.name}',
      debugShowCheckedModeBanner: false,
      theme: themeFor(look, Brightness.light, density: density),
      darkTheme: themeFor(look, Brightness.dark, density: density),
      builder: (context, child) => AppTextHost(language: language == null || language.isEmpty ? null : language, child: child ?? const SizedBox.shrink()),
      home: switch (item.kind) {
        PopoutItem.file => _FileWindow(item: item, link: link),
        PopoutItem.terminal => Material(child: DeferredPage(load: terminal_kit.loadLibrary, build: () => terminal_kit.TerminalWindow(link: link))),
        _ => Scaffold(body: Center(child: Builder(builder: (context) => Text(context.t('window.cannot_show', {'kind': item.kind}), key: const Key('popout-problem'))))),
      },
    );
  }
}

class _FileWindow extends StatefulWidget {
  const _FileWindow({required this.item, required this.link});

  final PopoutItem item;
  final ChatViewLink link;

  @override
  State<_FileWindow> createState() => _FileWindowState();
}

class _FileWindowState extends State<_FileWindow> {
  late final bool _writable = widget.item.args['write'] == '1';
  late final LinkedFiles _files = LinkedFiles.of(widget.link, writable: _writable);

  @override
  void dispose() {
    unawaited(_files.close());
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final args = widget.item.args;
    return Scaffold(
      body: FilesPanel(
        files: _files,
        root: args['root'] ?? '',
        reveal: args['path'] == null ? null : FileReveal(args['path']!),
        canWrite: _writable,
      ),
    );
  }
}
