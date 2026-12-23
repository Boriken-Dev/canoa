import 'dart:convert';

import 'package:caney/shell.dart' show LayoutStore, PanelFocus, PanelSlot, ShellFrameController, ShellLayout;
import 'package:flutter/foundation.dart';

import '../brand.dart';

export 'package:caney/shell.dart' show LayoutStore, MemoryLayoutStore, PanelSlot;

/// Whether each panel has anything to show where it is asked for, and what says when that may change.
typedef PanelOffers = ({Listenable changes, bool Function(PanelSlot slot) has});

/// caney's [ShellLayout], kept in `layout.json` beside canoa.cfg or in the host's state, with Canoa's sizes for its panels and two
/// links: the frame, whose part shown alone gives way to a panel or an index asked for, and what says whether a panel has anything
/// to show.
class CanoaLayout extends ShellLayout {
  CanoaLayout({super.store}) : super(onError: _log);

  static void _log(Object error, StackTrace stack) => debugPrint('${Brand.name} layout: $error');

  /// The section shown before the person chooses one.
  static const conversations = 'conversations';

  /// The narrowest and widest a section's index may be.
  static const minIndex = 200.0, maxIndex = 480.0;

  /// The right and the bottom panels' sizes, the smallest each may be, and the most of the window's width or height each may take.
  static const rightMin = 320.0, rightDefault = 420.0, bottomMin = 140.0, bottomDefault = 260.0;
  static const rightShare = .5, bottomShare = .6;

  @override
  String get section => super.section ?? conversations;

  /// The width of [id]'s index, [fallback] until the person drags it.
  double indexWidth(String id, double fallback) => (sideWidth(id) ?? fallback).clamp(minIndex, maxIndex);

  /// The frame that draws this layout.
  ShellFrameController? frame;

  PanelOffers? _offers;
  final _had = <PanelSlot, bool>{};

  /// Says whether each panel has anything to show; one with nothing is not drawn, and is open again once it has. Null, when the
  /// frame goes, tells no one.
  void offerPanels(PanelOffers? offers) {
    _offers?.changes.removeListener(_offersChanged);
    _offers = offers;
    _had.clear();
    offers?.changes.addListener(_offersChanged);
    _offersChanged();
  }

  void _offersChanged() {
    var changed = false;
    for (final slot in PanelSlot.values) {
      final has = _has(slot);
      if (_had[slot] != has) changed = _had.containsKey(slot) || changed;
      _had[slot] = has;
    }
    if (changed) notifyListeners();
  }

  bool _has(PanelSlot slot) => _offers?.has(slot) ?? true;

  @override
  bool panelOpen(PanelSlot slot) => super.panelOpen(slot) && _has(slot);

  /// Ends a part of the frame shown alone; whether one was.
  bool _endAlone() {
    final control = frame?.frame;
    if (control == null || control.focus == PanelFocus.none) return false;
    control.setFocus(PanelFocus.none);
    return true;
  }

  /// Hides or shows only [id]'s index; while a part is shown alone it ends that and shows the index.
  @override
  void toggleSide(String id) => _endAlone() ? setSideCollapsed(id, false) : super.toggleSide(id);

  /// Shows or hides a panel; while a part is shown alone it ends that and shows the panel.
  @override
  void togglePanel(PanelSlot slot) => setPanelOpen(slot, _endAlone() || !super.panelOpen(slot));

  /// Shows a panel without hiding it when it is shown; a part shown alone gives way to it.
  void showPanel(PanelSlot slot) {
    _endAlone();
    setPanelOpen(slot, true);
  }

  @override
  void reset() {
    _endAlone();
    super.reset();
  }

  @override
  void dispose() {
    _offers?.changes.removeListener(_offersChanged);
    super.dispose();
  }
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
