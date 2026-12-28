import 'package:caney/caney.dart' show AppWindows, AppWindowsScope;
import 'package:canoa/chat/conversation_panels.dart';
import 'package:canoa/l10n/app_text.dart';
import 'package:canoa/session_store.dart';
import 'package:canoa/shell/app_palette.dart' show ConversationHandle;
import 'package:canoa/shell/canoa_layout.dart';
import 'package:canoa/shell/layout_controls.dart';
import 'package:canoa/shell/rail_foot.dart';
import 'package:canoa/shell/shell.dart';
import 'package:canoa/shell/surface.dart';
import 'package:canoa/theme/look.dart';
import 'package:material_ui/material_ui.dart';

/// The conversations section in Canoa's frame with the panels of [surfaces]: a header with the layout toggles over [main] (the
/// title of the conversation shown, by default), and the conversation's right and bottom panels.
class ConversationFrame {
  ConversationFrame(this.surfaces, {CanoaLayout? layout, SessionStore? store})
    : layout = layout ?? CanoaLayout(),
      store = store ?? SessionStore() {
    panels = ConversationPanels(store: this.store, surfaces: surfaces, layout: this.layout, handle: handle);
  }

  final WorkSurfaces surfaces;
  final CanoaLayout layout;
  final SessionStore store;
  final handle = ConversationHandle();
  late final ConversationPanels panels;

  /// Shows [session] as the conversation.
  void show(ChatSession session) => store.select(session.id);

  /// The app, with [windows] above it when given: the platform's windows a panel can go out to.
  Widget app({Widget? main, String language = 'en', AppWindows? windows, Brightness brightness = Brightness.dark}) {
    final app = _app(main: main, language: language, brightness: brightness);
    return windows == null ? app : AppWindowsScope(windows: windows, child: windows.host(app));
  }

  Widget _app({Widget? main, required String language, required Brightness brightness}) => MaterialApp(
    debugShowCheckedModeBanner: false,
    // A look builds its theme once, from the platform of that moment, and a test changes the platform: a new one each time.
    theme: appLook(id: canoaLook.id, label: canoaLook.label, light: canoaLook.light, dark: canoaLook.dark, chat: canoaChat).theme(brightness),
    builder: (context, child) => AppTextHost(language: language, child: child!),
    home: Builder(
      builder: (context) => CanoaFrame(
        layout: layout,
        offers: panels.offers,
        railFoot: const RailFoot(),
        sections: [
          canoaSection(
            id: CanoaLayout.conversations,
            label: 'Conversations',
            symbol: 'conversations',
            ownsLayoutToggles: true,
            main: main ?? _Conversation(frame: this),
            right: panels.panel(context, PanelSlot.right),
            bottom: panels.panel(context, PanelSlot.bottom),
          ),
        ],
      ),
    ),
  );

  void dispose() {
    panels.dispose();
    surfaces.dispose();
    store.dispose();
  }
}

class _Conversation extends StatelessWidget {
  const _Conversation({required this.frame});

  final ConversationFrame frame;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([frame.store, frame.surfaces]),
    builder: (context, _) {
      final session = frame.store.selected;
      return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        Material(
          child: Row(children: [
            const Spacer(),
            LayoutToggles(
              layout: frame.layout,
              section: CanoaLayout.conversations,
              hasIndex: true,
              hasRight: session != null && frame.surfaces.offers(session, SurfaceSlot.right),
              hasBottom: session != null && frame.surfaces.offers(session, SurfaceSlot.bottom),
            ),
          ]),
        ),
        Expanded(
          child: Material(key: const ValueKey('conversation'), child: Center(child: Text('conversation of ${session?.title}'))),
        ),
      ]);
    },
  );
}
