import 'package:caney/appearance.dart' show AppLook, LookSide;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' show ChatDensity;
import 'package:material_ui/material_ui.dart';

import '../brand.dart';
import 'look.dart';

/// The families the host lists (`looks/list`): one document per agent that carries a look, each with colour tokens for both
/// brightnesses. The app keeps Canoa's own look and the terminal's built in and draws every other family from these, so until a host
/// answers (and for a host that lists no such family) a family a config names draws in Canoa's look.
///
/// A token the document lacks, or holds in a form this app does not read, takes the Canoa look's value.
final class VendorLooks extends ChangeNotifier {
  final Map<String, _Document> _documents = {};
  // One list per detail until the answer changes, so that a look, and the themes it keeps, is the same one each time.
  final Map<ChatDensity, List<AppLook>> _looks = {};
  bool _answered = false;
  String? _problem;

  /// Whether the host has answered, whatever it listed.
  bool get answered => _answered;

  /// The ids of the families the host listed, in the order it listed them.
  List<String> get families => [..._documents.keys];

  /// The name a person reads for [id]'s family: the built-in look's, else the host's document's, else the id.
  String labelOf(String id) => switch (id) {
    canoaLookId => canoaLook.label,
    terminalLookId => terminalLook.label,
    _ => _documents[id]?.label ?? id,
  };

  /// Whether the host listed [id]'s family.
  bool has(String id) => _documents.containsKey(id);

  /// Why a host-supplied family draws in Canoa's look instead, or null when it does not (or [id] is built in).
  String? fallbackReason(String id) {
    if (id == canoaLookId || id == terminalLookId || has(id)) return null;
    if (_problem != null) return "The $id family comes from the host, which could not be asked ($_problem). ${Brand.name}'s look is shown.";
    if (!_answered) return "The $id family comes from the host, which has not answered yet. ${Brand.name}'s look is shown until it does.";
    return "This host lists no $id family. ${Brand.name}'s look is shown.";
  }

  /// The family whose vendor is [vendor], among those the host listed.
  String? familyOfVendor(String vendor) {
    for (final MapEntry(:key, :value) in _documents.entries) {
      if (value.vendor == vendor) return key;
    }
    return null;
  }

  /// The built-in looks and then the host's, drawn at [density].
  List<AppLook> withBuiltIn(ChatDensity density) => _looks[density] ??= List.unmodifiable([
    ...builtInLooks(density),
    for (final MapEntry(:key, :value) in _documents.entries) value.look(key, density),
  ]);

  /// Takes the host's answer to `looks/list`. A document that is not an object with a known `id` is skipped.
  void adopt(Object? answer) {
    final next = <String, _Document>{};
    final list = answer is Map ? answer['looks'] : null;
    if (list is List) {
      for (final item in list) {
        if (item is! Map) continue;
        final id = item['id'], vendor = item['vendor'], label = item['label'];
        // Canoa's and the terminal's looks are built in: a host does not replace them.
        if (id is! String || !isLookId(id) || id == canoaLookId || id == terminalLookId || vendor is! String) continue;
        final name = label is String ? label.trim() : '';
        next[id] = _Document(vendor, name.isEmpty ? id : name, item);
      }
    }
    _documents
      ..clear()
      ..addAll(next);
    _answered = true;
    _problem = null;
    _changed();
  }

  /// Notes that the host could not be asked, with [reason].
  void failed(String reason) {
    _problem = reason;
    _changed();
  }

  /// Forgets every document, as before a host has answered.
  void clear() {
    _documents.clear();
    _answered = false;
    _problem = null;
    _changed();
  }

  void _changed() {
    _looks.clear();
    notifyListeners();
  }
}

/// The families of the host this app reaches.
final VendorLooks vendorLooks = VendorLooks();

/// One document of `looks/list`, read into caney's form: a side of `colors`, `shell` and `sizes` for each brightness, and the
/// words of its `text`.
final class _Document {
  _Document(this.vendor, this.label, this._item);

  final String vendor;
  final String label;
  final Map<Object?, Object?> _item;

  AppLook look(String id, ChatDensity density) {
    final base = canoaLook;
    final read = AppLook.fromJson(
      <String, Object?>{
        'light': ?_caneySide(_item['light'], base.light),
        'dark': ?_caneySide(_item['dark'], base.dark),
        'text': ?_item['text'],
      },
      base: base,
      id: id,
      // The document comes from a provider the host loaded, and words for the shell and the language's name are part of a look.
      trustWords: true,
    );
    return appLook(
      id: id,
      label: label,
      light: _hairlined(read.light, _item['light']),
      dark: _hairlined(read.dark, _item['dark']),
      words: read.words,
      chat: (brightness) => _chat(brightness),
      density: density,
    );
  }

  /// A side of the host's flat tokens as caney spells one; null when the document has no such brightness, which then draws as
  /// Canoa's does.
  static Map<String, Object?>? _caneySide(Object? side, LookSide base) {
    if (side is! Map) return null;
    final colors = <String, Object?>{
      for (final (from, to) in const [
        ('page', 'bg'), ('surface', 'surface'), ('raised', 'raised'), ('border', 'border'), ('text', 'text'), ('muted', 'muted'),
        ('accent', 'accent'), ('onAccent', 'onAccent'), ('success', 'success'), ('warning', 'warning'), ('danger', 'danger'),
      ])
        to: ?_colour(side[from]),
    };
    final shell = <String, Object?>{
      for (final name in const ['rail', 'bar', 'selected']) name: ?_colour(side[name]),
      // The row selected is written in the look's own text.
      'onSelected': _colour(side['text']) ?? _hex(base.tokens.text),
    };
    final sizes = <String, Object?>{for (final name in const ['radius', 'controlRadius', 'railWidth']) name: ?_number(side[name])};
    return {'colors': colors, 'shell': shell, 'sizes': sizes};
  }

  /// A document without a hairline takes one from its own muted text over its own page.
  static LookSide _hairlined(LookSide read, Object? side) {
    if (side is! Map || _colour(side['border']) != null) return read;
    final tokens = read.tokens;
    return read.copyWith(tokens: tokens.copyWith(border: Color.alphaBlend(tokens.muted.withValues(alpha: 0.3), tokens.bg)));
  }

  ChatTokens _chat(Brightness brightness) {
    final side = _item[brightness == Brightness.dark ? 'dark' : 'light'];
    final chat = side is Map ? side['chat'] : null;
    final fallback = canoaChat(brightness);
    if (chat is! Map) return fallback;
    Color? read(String name) => switch (_colour(chat[name])) {
      final String hex => Color(0xFF000000 | int.parse(hex.substring(1), radix: 16)),
      null => null,
    };
    return (
      user: read('user') ?? fallback.user,
      notice: read('notice') ?? fallback.notice,
      added: read('added') ?? fallback.added,
      removed: read('removed') ?? fallback.removed,
      code: read('code') ?? fallback.code,
    );
  }

  static final _solid = RegExp(r'^#[0-9a-fA-F]{6}$');

  /// `#RRGGBB`, or null for anything else.
  static String? _colour(Object? value) => value is String && _solid.hasMatch(value) ? value : null;

  static String _hex(Color color) => '#${(color.toARGB32() & 0xFFFFFF).toRadixString(16).padLeft(6, '0')}';

  static double? _number(Object? value) => value is num && value.isFinite && value >= 0 ? value.toDouble() : null;
}
