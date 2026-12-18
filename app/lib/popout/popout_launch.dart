import 'package:caney/caney.dart' show WindowLaunch;

import '../brand.dart';
import 'popout_window.dart';

/// What a window that is a second copy of the app is told when it starts, as this app reads caney's [WindowLaunch]: which link to
/// attach by and how to draw.
final class PopoutLaunch {
  const PopoutLaunch({required this.link, required this.title, this.look = 'canoa', this.density = 'normal', this.session, this.item});

  /// The launch [window] holds: a window of [conversationKind] shows a conversation and any other kind is an item.
  factory PopoutLaunch.of(WindowLaunch window) {
    final item = window.kind == conversationKind || window.kind.isEmpty
        ? null
        : PopoutItem(window.kind, {
            for (final MapEntry(:key, :value) in window.args.entries)
              if (key.startsWith(itemPrefix)) key.substring(itemPrefix.length): value,
          });
    return PopoutLaunch(
      link: window.link,
      title: window.title.isEmpty ? Brand.name : window.title,
      look: window.args['look'] ?? 'canoa',
      density: window.args['density'] ?? 'normal',
      session: window.session ?? window.args['session'],
      item: item,
    );
  }

  /// The key the session is known by in the browser extension's worker, when this window runs there.
  final String? session;

  /// A name both ends of the link know, which only the window that opened this one and this one hold.
  final String link;
  final String title;

  /// The names of the app's own look and density.
  final String look, density;

  /// What the window draws in place of a conversation; null for a conversation.
  final PopoutItem? item;

  /// The launch as caney carries it, for the calls that take one.
  WindowLaunch toWindow() => WindowLaunch(
    link: link,
    kind: item?.kind ?? conversationKind,
    title: title,
    session: session,
    args: {'look': look, 'density': density},
  );
}
