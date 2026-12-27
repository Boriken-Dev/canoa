import 'dart:async';

import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' as chat;
import 'package:material_ui/material_ui.dart';

import '../l10n/app_text.dart';
import '../session_store.dart';
import '../tabs/session_tab_strip.dart';
import '../shell/window_notices.dart';
import '../theme/look.dart';
import '../chat/reply_voice.dart' show replyRenderers;
import '../voice/reply_speaker.dart';
import 'popout_hub.dart';
import 'popout_view.dart';

/// What a tab's menu offers for [session] in the window [key]: moving it to a window of its own, to another window or back to the
/// main window, and closing it. A failure to move says why in the window's notices.
List<TabAction> tabActions(BuildContext context, PopoutHub hub, String key, ChatSession session) {
  final text = AppText.of(context);
  final failed = windowFailure(context);
  Future<void> run(Future<void> Function() move) async {
    try {
      await move();
    } on Object catch (error) {
      failed(error, tryAgain: () => unawaited(run(move)));
    }
  }

  Future<void> pick() async {
    final windows = hub.otherWindows(except: key);
    final chosen = await showDialog<String>(
      context: context,
      builder: (dialog) => SimpleDialog(
        title: Text(text('tab.pick_window')),
        children: [
          for (final window in windows)
            SimpleDialogOption(
              key: Key('tab-window-${window.id}'),
              onPressed: () => Navigator.of(dialog).pop(window.id),
              child: Text(window.tabs > 1 ? text('tab.window_more', {'title': window.title, 'count': '${window.tabs - 1}'}) : window.title),
            ),
        ],
      ),
    );
    if (chosen != null) await run(() => hub.moveToWindow(session, chosen));
  }

  return [
    if (hub.canMove(session)) ...[
      if (key == PopoutHub.mainKey || hub.tabsOf(key)!.length > 1)
        TabAction(const Key('tab-move-new'), text('tab.move_new'), Icons.open_in_new, () => unawaited(run(() => hub.moveToNewWindow(session)))),
      if (hub.otherWindows(except: key).isNotEmpty) TabAction(const Key('tab-move-to'), text('tab.move_to'), Icons.drive_file_move_outlined, () => unawaited(pick())),
      if (key != PopoutHub.mainKey) TabAction(const Key('tab-move-back'), text('tab.move_back'), Icons.close_fullscreen, () => unawaited(run(() => hub.moveBack(session)))),
    ],
  ];
}

/// The strip of the window [windowKey]: its tabs, which of them is shown, and what each can do. Draws nothing for a window that
/// has no use for one.
class HubTabStrip extends StatelessWidget {
  const HubTabStrip({super.key, required this.hub, required this.windowKey});

  final PopoutHub hub;
  final String windowKey;

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: Listenable.merge([hub, hub.store]),
      builder: (context, _) {
        if (!hub.showsStrip(windowKey)) return const SizedBox.shrink();
        final sessions = hub.sessionsIn(windowKey);
        return SessionTabStrip(
          sessions: sessions,
          current: hub.currentIn(windowKey),
          onSelect: (session) => hub.selectTab(windowKey, session),
          onReorder: (from, to) => hub.reorder(windowKey, from, to),
          actions: (session) => tabActions(context, hub, windowKey, session),
          onClose: (session) => hub.closeTab(windowKey, session),
          onRename: hub.store.rename,
        );
      },
    );
  }
}

/// A window of its own holding sessions as tabs: a strip, and under it the conversation of the tab shown. Every tab keeps its
/// conversation alive, so a message half written stays where it is while another tab is shown.
class TabbedWindow extends StatelessWidget {
  const TabbedWindow({super.key, required this.hub, required this.windowId});

  final PopoutHub hub;
  final String windowId;

  @override
  Widget build(BuildContext context) {
    final body = _Body(hub: hub, windowId: windowId);
    final frame = hub.frame;
    if (frame != null) return Builder(builder: (context) => frame(context, body));
    final look = LookId.named(hub.look) ?? LookId.canoa;
    final density = chat.ChatDensity.named(hub.density) ?? chat.ChatDensity.normal;
    return MaterialApp(
      debugShowCheckedModeBanner: false,
      theme: themeFor(look, Brightness.light, density: density),
      darkTheme: themeFor(look, Brightness.dark, density: density),
      builder: (context, child) => WindowNotices(child: child!),
      home: body,
    );
  }
}

class _Body extends StatelessWidget {
  const _Body({required this.hub, required this.windowId});

  final PopoutHub hub;
  final String windowId;

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      body: Column(children: [
        HubTabStrip(hub: hub, windowKey: windowId),
        Expanded(
          child: ListenableBuilder(
            listenable: Listenable.merge([hub, hub.store]),
            builder: (context, _) {
              final current = hub.currentIn(windowId);
              return Stack(fit: StackFit.expand, children: [
                for (final session in hub.sessionsIn(windowId))
                  if (hub.conversationIn(windowId, session.id) case final conversation?)
                    Offstage(
                      key: ValueKey('tab-body-${session.id}'),
                      offstage: session.id != current,
                      child: TickerMode(
                        enabled: session.id == current,
                        child: PopoutChat(
                          conversation: conversation,
                          kit: hub.kit(),
                          onDock: () => unawaited(hub.moveBack(session)),
                          renderers: switch (hub.speakerIn(windowId, session.id)) {
                            final ReplySpeaker speaker => replyRenderers(speaker).merge(hub.renderers()),
                            null => hub.renderers(),
                          },
                          speaker: hub.speakerIn(windowId, session.id),
                        ),
                      ),
                    ),
              ]);
            },
          ),
        ),
      ]),
    );
  }
}
