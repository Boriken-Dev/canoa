import 'dart:async';
import 'dart:convert';

import 'package:caney/shell.dart' show ItemTree, ShellMenuItem, TreeController, TreeRow;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart';
import 'package:flutter/services.dart' show KeyDownEvent, LogicalKeyboardKey;
import 'package:material_ui/material_ui.dart';
import 'package:toml/toml.dart';
import 'package:yaml/yaml.dart';

import '../../copy_notice.dart';
import '../../l10n/app_text.dart';
import '../../theme/look.dart';
import 'file_sample.dart';
import 'file_viewer.dart';
import 'text_viewer.dart';

/// The data formats the tree reads.
enum StructuredFormat {
  json('JSON'),
  yaml('YAML'),
  toml('TOML');

  const StructuredFormat(this.label);

  final String label;

  /// The format of a file of MIME type [type], or null.
  static StructuredFormat? of(String type) => switch (type) {
    'application/json' || 'text/json' => json,
    'application/yaml' || 'application/x-yaml' || 'text/yaml' || 'text/x-yaml' => yaml,
    'application/toml' || 'text/toml' => toml,
    _ => null,
  };
}

/// [text] read as [format] into maps, lists and scalars; throws [FormatException] for what is not that format.
Object? parseStructured(String text, StructuredFormat format) {
  try {
    return switch (format) {
      StructuredFormat.json => jsonDecode(text),
      StructuredFormat.yaml => _plain(loadYaml(text)),
      StructuredFormat.toml => _plain(TomlDocument.parse(text).toMap()),
    };
  } on FormatException {
    rethrow;
  } on Object catch (error) {
    // The TOML reader's own exceptions are not FormatExceptions.
    throw FormatException('$error');
  }
}

/// A YAML or TOML value as plain maps with text keys, lists and scalars; anything else (a date) as its text.
Object? _plain(Object? value) => switch (value) {
  Map() => {for (final MapEntry(:key, :value) in value.entries) '$key': _plain(value)},
  List() => [for (final each in value) _plain(each)],
  null || String() || num() || bool() => value,
  YamlScalar() => _plain(value.value),
  _ => '$value',
};

/// JSON, YAML or TOML as a tree to open and shut, a scalar coloured by what it is. A document that does not read as its format says
/// so and is shown as text instead.
class StructuredViewer extends FileViewer {
  const StructuredViewer();

  static const String viewerId = 'tree';

  @override
  String get id => viewerId;
  @override
  String get labelKey => 'files.viewer.tree';
  @override
  Set<String> get mimeTypes => const {
    'application/json',
    'text/json',
    'application/yaml',
    'application/x-yaml',
    'text/yaml',
    'text/x-yaml',
    'application/toml',
    'text/toml',
  };
  @override
  int get priority => 10;

  /// A document cut short by the preview's size is not a document, so it is read as text.
  @override
  bool canShow(FileSample sample) => sample.isText && !sample.truncated;

  @override
  Widget build(BuildContext context, FileViewRequest request) =>
      StructuredTree(key: ValueKey('tree ${request.sample.path}'), sample: request.sample, format: StructuredFormat.of(request.type) ?? StructuredFormat.json);
}


/// One value of a document and where it is: a map's value by its key, a list's by its place, the whole document at the top.
final class DataNode {
  DataNode(this.id, this.key, this.value, this.path, this.depth);

  /// Its place among what is beside it, from the top: no two values of a document have the same, whatever the keys are.
  final String id;

  /// The map key or list place; null for the whole document.
  final String? key;
  final Object? value;

  /// How to reach it from the top as a person writes it: `a.b[3].c`.
  final String path;
  final int depth;

  bool get isCollection => value is Map || value is List;

  /// The values inside a map or list, made when first asked for.
  late final List<DataNode> inside = switch (value) {
    final Map map => [
      for (final (at, MapEntry(:key, :value)) in map.entries.indexed) DataNode('$id/$at', '$key', value, _into(path, '$key'), depth + 1),
    ],
    final List list => [
      for (final (at, value) in list.indexed) DataNode('$id/$at', '$at', value, '$path[$at]', depth + 1),
    ],
    _ => const [],
  };

  /// What a map or list holds, as a count in braces or brackets; a scalar as JSON, a string with what hides in it shown.
  late final String text = switch (value) {
    final Map map => '{${map.length}}',
    final List list => '[${list.length}]',
    null => 'null',
    final String string => jsonEncode(visibleText(string)),
    final other => '$other',
  };

  /// What a filter looks in: the key and the value, in lower case.
  late final String searched = '${key ?? ''} $text'.toLowerCase();

  /// What a screen reader reads, and what is found by typing: the key and the value, each cut where it is long.
  late final String name = key == null ? cut(text) : '${cut(visibleText(key!))}: ${cut(text)}';

  /// The most characters of a key or a value that [name] holds.
  static const int nameLength = 200;

  static String cut(String text) => text.length <= nameLength ? text : '${text.substring(0, nameLength)}…';

  static final RegExp _plain = RegExp(r'^[A-Za-z_][A-Za-z0-9_]*$');

  static String _into(String path, String key) {
    if (_plain.hasMatch(key)) return path.isEmpty ? key : '$path.$key';
    return '$path[${jsonEncode(key)}]';
  }

  /// The value as text to copy: a string as it is, a map or list as indented JSON.
  String get copy => switch (value) {
    final String string => string,
    Map() || List() => const JsonEncoder.withIndent('  ').convert(value),
    null => 'null',
    final other => '$other',
  };

  /// The values in this one and in all it holds, this one first.
  Iterable<DataNode> get all sync* {
    final pending = <DataNode>[this];
    while (pending.isNotEmpty) {
      final next = pending.removeLast();
      yield next;
      pending.addAll(next.inside.reversed);
    }
  }
}

/// The tree of one file.
class StructuredTree extends StatefulWidget {
  const StructuredTree({super.key, required this.sample, required this.format});

  final FileSample sample;
  final StructuredFormat format;

  /// How long after the last key the filter is applied, so that a document of tens of thousands of values is looked in once.
  static const Duration filterDelay = Duration(milliseconds: 250);

  @override
  State<StructuredTree> createState() => _StructuredTreeState();
}

class _StructuredTreeState extends State<StructuredTree> {
  DataNode? _root;
  String? _problem;
  final TreeController _tree = TreeController();
  final TextEditingController _field = TextEditingController();
  Timer? _later;

  /// What the filter is now, which lags behind the field by [StructuredTree.filterDelay], and how many values match it.
  String _filter = '';
  int _matches = 0;

  @override
  void initState() {
    super.initState();
    _read();
  }

  @override
  void didUpdateWidget(StructuredTree old) {
    super.didUpdateWidget(old);
    if (old.sample != widget.sample || old.format != widget.format) _read();
  }

  @override
  void dispose() {
    _later?.cancel();
    _tree.dispose();
    _field.dispose();
    super.dispose();
  }

  void _read() {
    try {
      final parsed = widget.sample.memo('tree ${widget.format.name}', () => parseStructured(widget.sample.text ?? '', widget.format));
      _root = widget.sample.memo('tree nodes ${widget.format.name}', () => DataNode('', null, parsed, '', 0));
      _problem = null;
    } on FormatException catch (error) {
      _root = null;
      _problem = error.message;
    }
    _later?.cancel();
    _field.clear();
    _filter = '';
    _matches = 0;
  }

  void _typed(String text) {
    _later?.cancel();
    _later = Timer(StructuredTree.filterDelay, () => _apply(text));
    setState(() {});
  }

  void _apply(String text) {
    if (!mounted) return;
    final root = _root;
    final words = text.toLowerCase().split(RegExp(r'\s+')).where((word) => word.isNotEmpty).toList();
    setState(() {
      _filter = text;
      _matches = root == null || words.isEmpty ? 0 : root.all.where((node) => words.every(node.searched.contains)).length;
    });
  }

  void _clear() {
    _field.clear();
    _later?.cancel();
    _apply('');
  }

  @override
  Widget build(BuildContext context) {
    final look = context.chatLook;
    final t = context.t;
    if (_problem != null) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 12, 16, 0),
            child: Text(
              t('files.tree.unreadable', {'format': widget.format.label, 'reason': _problem}),
              key: const ValueKey('tree problem'),
              style: TextStyle(color: Theme.of(context).colorScheme.error, fontSize: 12),
            ),
          ),
          Expanded(child: TextLines(text: widget.sample.text ?? '', language: languageOfSample(widget.sample))),
        ],
      );
    }
    final root = _root!;
    final mono = TextStyle(fontFamily: CanoaLook.monospaceFont, fontSize: 12, color: look.text);
    final filtering = _filter.trim().isNotEmpty;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(12, 6, 12, 2),
          child: Focus(
            canRequestFocus: false,
            onKeyEvent: (node, event) {
              if (event is! KeyDownEvent || event.logicalKey != LogicalKeyboardKey.escape || _field.text.isEmpty) return KeyEventResult.ignored;
              _clear();
              return KeyEventResult.handled;
            },
            child: TextField(
              key: const ValueKey('tree filter'),
              controller: _field,
              onChanged: _typed,
              decoration: InputDecoration(
                isDense: true,
                hintText: t('files.tree.filter'),
                prefixIcon: const Icon(Icons.search, size: 18),
                suffixIcon: _field.text.isEmpty
                    ? null
                    : IconButton(
                        key: const ValueKey('tree filter clear'),
                        tooltip: t('files.filter_clear'),
                        icon: const Icon(Icons.close, size: 16),
                        onPressed: _clear,
                      ),
              ),
            ),
          ),
        ),
        if (filtering)
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 0, 16, 4),
            child: Text(
              _matches == 0 ? t('files.tree.no_match') : (_matches == 1 ? t('files.tree.match_one') : t('files.tree.matches', {'n': '$_matches'})),
              key: const ValueKey('tree matches'),
              style: TextStyle(color: look.muted, fontSize: 12),
            ),
          ),
        Expanded(
          child: ItemTree<DataNode>(
            key: const ValueKey('tree rows'),
            label: widget.sample.name,
            roots: [root],
            children: (node) => node.inside,
            itemId: (node) => node.id,
            name: (node) => node.name,
            searched: (node) => node.searched,
            startsOpen: (node) => node.depth <= 1,
            controller: _tree,
            filter: _filter,
            selectableText: true,
            padding: const EdgeInsets.symmetric(vertical: 8, horizontal: 8),
            menu: (node) => [
              ShellMenuItem(
                label: t('files.tree.copy_value'),
                icon: Icons.copy,
                onPressed: () => unawaited(copyWithNotice(context, node.copy, done: t('files.tree.value_copied'))),
              ),
              if (node.path.isNotEmpty)
                ShellMenuItem(
                  label: t('files.copy_path'),
                  icon: Icons.account_tree_outlined,
                  onPressed: () => unawaited(copyWithNotice(context, node.path, done: t('files.path_copied', {'path': node.path}))),
                ),
            ],
            row: (context, node) => TreeRow(
              title: Text.rich(
                TextSpan(
                  style: mono,
                  children: [
                    if (node.key != null) TextSpan(text: '${visibleText(node.key!)}: ', style: TextStyle(color: look.accent, fontWeight: FontWeight.w600)),
                    TextSpan(
                      text: node.text,
                      style: TextStyle(
                        color: switch (node.value) {
                          Map() || List() || null => look.muted,
                          bool() => look.warning,
                          num() => look.accent,
                          _ => look.success,
                        },
                      ),
                    ),
                  ],
                ),
                maxLines: 6,
                overflow: TextOverflow.ellipsis,
              ),
            ),
          ),
        ),
      ],
    );
  }
}
