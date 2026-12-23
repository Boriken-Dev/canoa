import 'dart:convert';
import 'dart:math' as math;

import 'package:caney/shell.dart' show LayoutStore, PanelSlot, ShellLayout;
import 'package:flutter/foundation.dart';

import '../brand.dart';

export 'package:caney/shell.dart' show LayoutStore, MemoryLayoutStore, PanelSlot;

/// What fills the main area when the person asks for one part alone: the conversation, or one of the panels.
enum PanelFocus { none, main, right, bottom }

/// caney's [ShellLayout], kept in `layout.json` beside canoa.cfg or in the host's state, with what Canoa's own panels need until
/// caney's frame places them: the part shown alone, which is not kept, and the panels' sizes.
class CanoaLayout extends ShellLayout {
  CanoaLayout({super.store}) : super(onError: _log);

  static void _log(Object error, StackTrace stack) => debugPrint('${Brand.name} layout: $error');

  /// The section shown before the person chooses one.
  static const conversations = 'conversations';

  /// The narrowest and widest a section's index may be.
  static const minIndex = 200.0, maxIndex = 480.0;

  /// The right and the bottom panels' sizes, and the smallest each may be. The right one is at most half the window, which the
  /// view enforces since only it knows the window.
  static const rightMin = 320.0, rightDefault = 420.0, bottomMin = 140.0, bottomDefault = 260.0;

  @override
  String get section => super.section ?? conversations;

  /// The width of [id]'s index, [fallback] until the person drags it.
  double indexWidth(String id, double fallback) => (sideWidth(id) ?? fallback).clamp(minIndex, maxIndex);

  /// The size [slot]'s panel is drawn at, before the window bounds it.
  double panelExtent(PanelSlot slot) => switch (slot) {
    PanelSlot.right => math.max(panelSize(slot) ?? rightDefault, rightMin),
    PanelSlot.bottom => math.max(panelSize(slot) ?? bottomDefault, bottomMin),
  };

  /// The part shown alone, if any; the panels and side panes stay as they were, so Restore layout is exact.
  PanelFocus get focus => _focus;
  PanelFocus _focus = PanelFocus.none;

  /// Shows the conversation alone, or one panel alone.
  void focusOn(PanelFocus part) {
    if (_focus == part) return;
    _focus = part;
    notifyListeners();
  }

  /// Ends a part shown alone, returning to the arrangement it left.
  void restore() => focusOn(PanelFocus.none);

  /// Hides or shows only [id]'s index; while a part is shown alone it ends that and shows the index.
  @override
  void toggleSide(String id) {
    if (_focus == PanelFocus.none) return super.toggleSide(id);
    _focus = PanelFocus.none;
    notifyListeners();
    setSideCollapsed(id, false);
  }

  /// Shows or hides a panel; while a part is shown alone it ends that and shows the panel.
  @override
  void togglePanel(PanelSlot slot) {
    if (_focus == PanelFocus.none) return super.togglePanel(slot);
    _focus = PanelFocus.none;
    notifyListeners();
    setPanelOpen(slot, true);
  }

  /// A panel closed while shown alone gives the area back.
  @override
  void setPanelOpen(PanelSlot slot, bool open) {
    if (!open && _focus == _focusOf(slot)) {
      _focus = PanelFocus.none;
      notifyListeners();
    }
    super.setPanelOpen(slot, open);
  }

  /// Shows a panel without hiding it when it is shown; the conversation shown alone gives way to it.
  void showPanel(PanelSlot slot) {
    if (panelOpen(slot) && _focus == PanelFocus.none) return;
    if (_focus == PanelFocus.main) {
      _focus = PanelFocus.none;
      notifyListeners();
    }
    setPanelOpen(slot, true);
  }

  @override
  void reset() {
    _focus = PanelFocus.none;
    super.reset();
  }

  static PanelFocus _focusOf(PanelSlot slot) => switch (slot) {
    PanelSlot.right => PanelFocus.right,
    PanelSlot.bottom => PanelFocus.bottom,
  };
}

/// A [LayoutStore] that reads a layout as Canoa wrote it before caney kept it, and hands it over in caney's form; what it writes is
/// caney's form already.
final class EarlierLayoutStore implements LayoutStore {
  EarlierLayoutStore(this._kept);

  final LayoutStore _kept;

  @override
  Future<String?> read() async => upgradeLayout(await _kept.read());

  @override
  Future<void> write(String text) => _kept.write(text);
}

/// [text] in caney's form: an index's `indexWidth` becomes its `width`; `panels.rightOpen`, `bottomOpen`, `rightWidth` and
/// `bottomHeight` become `panels.right` and `panels.bottom`, a size only when it is not the default Canoa always wrote. Anything
/// else, a text that is not JSON too, is returned as it is.
String? upgradeLayout(String? text) {
  if (text == null) return null;
  final Object? json;
  try {
    json = jsonDecode(text);
  } on FormatException {
    return text;
  }
  if (json is! Map<String, Object?>) return text;
  var changed = false;
  if (json['sections'] case final Map<String, Object?> sections) {
    for (final side in sections.values) {
      if (side is Map<String, Object?> && side.containsKey('indexWidth')) {
        final width = side.remove('indexWidth');
        if (width is num && !side.containsKey('width')) side['width'] = width;
        changed = true;
      }
    }
  }
  if (json['panels'] case final Map<String, Object?> panels
      when const ['rightOpen', 'bottomOpen', 'rightWidth', 'bottomHeight'].any(panels.containsKey)) {
    Map<String, Object?> panel(Object? open, Object? size, double kept) => {
      if (open == true) 'open': true,
      if (size is num && size != kept) 'size': size,
    };
    final right = panel(panels['rightOpen'], panels['rightWidth'], CanoaLayout.rightDefault);
    final bottom = panel(panels['bottomOpen'], panels['bottomHeight'], CanoaLayout.bottomDefault);
    json['panels'] = {if (right.isNotEmpty) 'right': right, if (bottom.isNotEmpty) 'bottom': bottom};
    changed = true;
  }
  return changed ? jsonEncode(json) : text;
}
