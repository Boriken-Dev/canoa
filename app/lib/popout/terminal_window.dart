import 'dart:async';

import 'package:coqui_acp_chat/experimental.dart' show ChatViewLink;
import 'package:material_ui/material_ui.dart';

import '../l10n/app_text.dart';
import '../surfaces/terminal_controller.dart';
import '../surfaces/terminal_panel.dart';
import 'item_terminal.dart';

/// The window of a terminal: the shells of the page that opened it, drawn over [link].
class TerminalWindow extends StatefulWidget {
  const TerminalWindow({super.key, required this.link});

  final ChatViewLink link;

  @override
  State<TerminalWindow> createState() => _TerminalWindowState();
}

class _TerminalWindowState extends State<TerminalWindow> {
  late final LinkedTerminals _host = LinkedTerminals(widget.link, onTabs: _tabs, onTab: _tab);
  TerminalWorkspace? _workspace;
  Timer? _asking;
  var _asked = 0;
  var _gaveUp = false;

  @override
  void initState() {
    super.initState();
    // The page that holds the shells may not be listening in the first moment; it answers once it does.
    _ask();
    _asking = Timer.periodic(const Duration(milliseconds: 400), (_) => _ask());
  }

  void _ask() {
    if (_workspace != null) return;
    if (++_asked > 25) {
      _asking?.cancel();
      setState(() => _gaveUp = true);
      return;
    }
    _host.hello();
  }

  void _tabs(List<LinkedTab> tabs, int active) {
    if (_workspace != null || !mounted) return;
    _asking?.cancel();
    final workspace = TerminalWorkspace(host: _host, cwd: null);
    for (final tab in tabs) {
      _host.adopt(workspace, tab);
    }
    if (active >= 0 && active < workspace.tabs.length) workspace.activate(workspace.tabs[active]);
    setState(() => _workspace = workspace);
  }

  void _tab(LinkedTab tab) => _workspace == null ? null : _host.adopt(_workspace!, tab);

  @override
  void dispose() {
    _asking?.cancel();
    // The shells are the other page's: they are left running, and only the link is let go.
    unawaited(_host.close());
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final workspace = _workspace;
    if (workspace == null) {
      return Scaffold(
        body: Center(
          child: _gaveUp
              ? Text(context.t('window.terminal_lost'), key: const Key('popout-problem'), textAlign: TextAlign.center)
              : const CircularProgressIndicator(),
        ),
      );
    }
    return Scaffold(body: TerminalPanel(workspace: workspace, window: true, focusOnMount: true));
  }
}
