import 'dart:math' as math;

import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' as chat;
import 'package:material_ui/material_ui.dart';

import '../chat/composer.dart' show ComposerKit;
import '../chat/conversation_view.dart';
import '../l10n/app_text.dart';
import '../session_store.dart';
import '../shell/app_palette.dart' show ConversationHandle;
import '../shell/layout_state.dart';
import '../shell/surface.dart' show WorkSurfaces;
import '../theme/look.dart';
import 'assistant.dart';
import 'memories_view.dart';

/// The assistant's conversation over the right of the app. It draws the assistant's session of the store as the chat-only app does,
/// with a composer that has only the source and model pills; its header widens the conversation into the centre or pops it out into a
/// window of its own, as any conversation's does, and hides the panel.
class AssistantPanel extends StatefulWidget {
  const AssistantPanel({
    super.key,
    required this.controller,
    required this.store,
    required this.layout,
    required this.handle,
    this.kit = const ComposerKit(),
    this.renderers = chat.ChatRenderers.none,
  });

  /// The panel's width on a window wide enough to have a conversation beside it.
  static const width = 460.0;

  final AssistantController controller;
  final SessionStore store;
  final ShellLayout layout;

  /// The main conversation's handle, whose windows the panel's conversation pops out into.
  final ConversationHandle handle;
  final ComposerKit kit;
  final chat.ChatRenderers renderers;

  @override
  State<AssistantPanel> createState() => _AssistantPanelState();
}

class _AssistantPanelState extends State<AssistantPanel> {
  /// The panel's own, so that its composer and find bar are not the main conversation's.
  final _handle = ConversationHandle();
  final _surfaces = WorkSurfaces(const []);

  @override
  void dispose() {
    _surfaces.dispose();
    super.dispose();
  }

  /// Whether the panel shows the memories in place of the conversation.
  bool _showMemories = false;

  void _setMemories(bool shown) => setState(() => _showMemories = shown);

  Widget _memoriesPage(BuildContext context) => Column(children: [
    Material(
      color: context.shellLook.bar,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
        child: Row(children: [
          IconButton(key: const Key('memories-back'), tooltip: context.t('memories.back'), icon: const Icon(Icons.arrow_back), onPressed: () => _setMemories(false)),
          Expanded(child: Text(context.t('memories.title'), style: const TextStyle(fontSize: 17, fontWeight: FontWeight.w600))),
          IconButton(key: const Key('assistant-hide'), tooltip: context.t('assistant.hide'), icon: const Icon(Icons.close), onPressed: widget.controller.hide),
        ]),
      ),
    ),
    Expanded(child: MemoriesView(key: const Key('memories-view'), client: widget.controller.memories)),
  ]);

  Widget _bare(BuildContext context, Widget child) => Column(children: [
    Material(
      color: context.shellLook.bar,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
        child: Row(children: [
          Expanded(child: Text(context.t('assistant.title'), style: const TextStyle(fontSize: 17, fontWeight: FontWeight.w600))),
          IconButton(
            key: const Key('assistant-memories'),
            tooltip: context.t('memories.title'),
            icon: const Icon(Icons.psychology_outlined),
            onPressed: () => _setMemories(true),
          ),
          IconButton(
            key: const Key('assistant-hide'),
            tooltip: context.t('assistant.hide'),
            icon: const Icon(Icons.close),
            onPressed: widget.controller.hide,
          ),
        ]),
      ),
    ),
    Expanded(child: Center(child: child)),
  ]);

  Widget _content(BuildContext context) {
    if (_showMemories) return _memoriesPage(context);
    final controller = widget.controller;
    final session = controller.session;
    if (session != null) {
      _handle
        ..popout = widget.handle.popout
        ..windows = widget.handle.windows;
      return ConversationView(
        key: ValueKey('assistant ${session.id}'),
        store: widget.store,
        narrow: false,
        handle: _handle,
        layout: widget.layout,
        surfaces: _surfaces,
        kit: widget.kit,
        renderers: widget.renderers,
        welcome: const SizedBox.shrink(),
        chatOnly: true,
        only: session,
        assistant: AssistantView(onHide: controller.hide, onWiden: controller.widenNow, onPoppedOut: controller.hide, onMemories: () => _setMemories(true)),
      );
    }
    if (controller.problem case final why?) {
      return _bare(
        context,
        Padding(
          padding: const EdgeInsets.all(24),
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            Text(context.t('assistant.failed', {'why': why}), key: const Key('assistant-problem'), textAlign: TextAlign.center),
            const SizedBox(height: 12),
            FilledButton(key: const Key('assistant-retry'), onPressed: controller.retry, child: Text(context.t('assistant.retry'))),
          ]),
        ),
      );
    }
    return _bare(
      context,
      Column(mainAxisSize: MainAxisSize.min, children: [
        const CircularProgressIndicator(),
        const SizedBox(height: 12),
        Text(context.t('assistant.opening')),
      ]),
    );
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([widget.controller, widget.store]),
    builder: (context, _) {
      if (!widget.controller.shown) return const SizedBox.shrink();
      return LayoutBuilder(
        builder: (context, box) => Align(
          alignment: Alignment.centerRight,
          child: SizedBox(
            key: const Key('assistant-panel'),
            width: math.min(box.maxWidth, AssistantPanel.width),
            child: Material(
              elevation: 8,
              color: Theme.of(context).colorScheme.surface,
              child: _content(context),
            ),
          ),
        ),
      );
    },
  );
}
