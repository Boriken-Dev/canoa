import 'package:caney/caney.dart' show WindowRefusal;
import 'package:caney/shell.dart' show NoticeKind, PanelPlacement, ShellWords;

import 'app_text.dart';

/// caney's shell in the person's language and the look's own words: every word it shows or reads out comes from [AppText].
final class CanoaShellWords extends ShellWords {
  const CanoaShellWords(this.text);

  final AppText text;

  @override
  String get sections => text('shell.sections');
  @override
  String badge(int count) => text('shell.badge', {'count': count});
  @override
  String get resize => text('shell.resize');
  @override
  String get resizeHint => text('shell.resize_hint');
  @override
  String pixels(int count) => text('shell.pixels', {'count': count});
  @override
  String get paletteLabel => text('shell.palette_label');
  @override
  String get paletteHint => text('shell.palette_hint');
  @override
  String get paletteNothing => text('shell.palette_nothing');
  @override
  String get paletteSearching => text('shell.palette_searching');
  @override
  String get paletteFailed => text('shell.palette_failed');
  @override
  String paletteResults(int count) => count == 1 ? text('shell.palette_result') : text('shell.palette_results', {'count': count});
  @override
  String get dismissNotice => text('shell.notice_dismiss');
  @override
  String noticesWaiting(int count) => text('shell.notices_waiting', {'count': count});
  @override
  String noticeKind(NoticeKind kind) => switch (kind) {
    NoticeKind.info => '',
    NoticeKind.success => text('shell.notice_success'),
    NoticeKind.warning => text('shell.notice_warning'),
    NoticeKind.error => text('shell.notice_error'),
  };
  @override
  String get more => text('shell.more');
  @override
  String get resizeSide => text('shell.resize_side');
  @override
  String resizePanel(String title) => switch (title) {
    // Canoa's two panels say which way each is resized, as a sentence in each language.
    _ when title == text('panel.right') => text('panel.resize_right'),
    _ when title == text('panel.bottom') => text('panel.resize_bottom'),
    _ => text('shell.resize_panel', {'title': title}),
  };
  @override
  String get panelWindow => text('shell.panel_window');
  @override
  String get panelBack => text('shell.panel_back');
  @override
  String get panelPlace => text('shell.panel_place');
  @override
  String panelPlacement(PanelPlacement? placement) => text(switch (placement) {
    null => 'shell.placement_auto',
    PanelPlacement.side => 'shell.placement_side',
    PanelPlacement.sheet => 'shell.placement_sheet',
    PanelPlacement.fullScreen => 'shell.placement_full_screen',
    PanelPlacement.window => 'shell.placement_window',
    PanelPlacement.hidden => 'shell.placement_hidden',
  });
  @override
  String get panelFocus => text('shell.panel_focus');
  @override
  String get panelRestore => text('shell.panel_restore');
  @override
  String get panelClose => text('shell.panel_close');
  @override
  String windowRefused(WindowRefusal? why) => text(why == WindowRefusal.blocked ? 'shell.window_blocked' : 'shell.window_unavailable');
  @override
  String get tryAgain => text('shell.try_again');
  @override
  String get panelMenu => text('shell.panel_menu');
  @override
  String tabPlace(int place, int count) => text('shell.tab_place', {'place': place, 'count': count});
  @override
  String tabMoved(String label, int place, int count) => text('shell.tab_moved', {'label': label, 'place': place, 'count': count});
  @override
  String tabsMore(int count) => count == 1 ? text('shell.tabs_more_one') : text('shell.tabs_more', {'count': count});
  @override
  String get tabAdd => text('shell.tab_add');
  @override
  String get tabRename => text('shell.tab_rename');
  @override
  String get tabClose => text('shell.tab_close');
  @override
  String tabMove({required bool right}) => text(right ? 'shell.tab_move_right' : 'shell.tab_move_left');
  @override
  String get tabName => text('shell.tab_name');
  @override
  String get menuLoading => text('shell.menu_loading');
  @override
  String get menuFailed => text('shell.menu_failed');
  @override
  String get menuEmpty => text('shell.menu_empty');
  @override
  String treeRow(String name, {required int level, required int place, required int count, required bool? open}) => [
    name,
    text('shell.tree_level', {'level': level}),
    text('shell.tree_place', {'place': place, 'count': count}),
    if (open != null) text(open ? 'shell.tree_open' : 'shell.tree_closed'),
  ].join(', ');
  @override
  String treeArrow(String name, {required bool open}) => text(open ? 'shell.tree_arrow_close' : 'shell.tree_arrow_open', {'name': name});
  @override
  String get treeOpen => text('shell.tree_open_item');
  @override
  String treeFailed(Object reason) => text('shell.tree_failed', {'reason': '$reason'});
  @override
  String get treeAgain => text('shell.try_again');
  @override
  String get treeNoMatch => text('shell.tree_no_match');
  @override
  String get treePartly => text('shell.tree_partly');
  @override
  String get openMenu => text('shell.open_menu');
  @override
  String get closeDialog => text('shell.close_dialog');

  @override
  bool operator ==(Object other) => other is CanoaShellWords && other.text == text;

  @override
  int get hashCode => text.hashCode;
}
