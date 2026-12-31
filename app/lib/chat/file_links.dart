import 'dart:async';

import 'package:caney/diff.dart' show DiffView, TextDiff, compareTexts;
import 'package:caney/markdown.dart' show MarkdownFilePress, MarkdownLinkPress, MarkdownWords;
import 'package:caney/shell.dart' as shell;
import 'package:caney/text.dart' show showHidden;
import 'package:coqui_acp_chat/coqui_acp_chat.dart';
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart';
import 'package:material_ui/material_ui.dart';

import '../highlight/highlighted.dart';
import '../voice/reply_speaker.dart';
import 'outputs.dart';
import 'reply_voice.dart';
import 'web_picture.dart';

final RegExp _trailingRange = RegExp(r'#L\d+(?:C\d+)?(?:-L?\d+(?:C\d+)?)?$', caseSensitive: false);
final RegExp _trailingLineCol = RegExp(r':\d+(?::\d+)?$');
final RegExp _windowsDrive = RegExp(r'^[A-Za-z]:[\\/]');
final RegExp _scheme = RegExp(r'^[A-Za-z][A-Za-z0-9+.-]*:');
final RegExp _fileWithExt = RegExp(r'^[\p{L}\p{N}\p{M}_. -]+\.[A-Za-z0-9]{1,12}$', unicode: true);
// \??\ is Windows' name for its object namespace, by which a share can be named too.
final RegExp _shareStart = RegExp(r'^(?:[\\/]{2}|[\\/]\?\?[\\/])');
final RegExp _driveUri = RegExp(r'^/[A-Za-z]:/');
const _inlinePathScheme = 'inline-path:';

/// Strips `:line(:col)` or `#Lline(-Lline)` from [raw], leaving a plain path candidate.
String _stripPosition(String raw) => raw.replaceFirst(_trailingRange, '').replaceFirst(_trailingLineCol, '');

/// Resolves [href] to a file path, joined to [root] when relative. Web addresses and fragments have no file path.
String? resolveFileLink(String href, {String? root}) {
  final trimmed = href.trim();
  if (trimmed.isEmpty || trimmed.startsWith('#')) return null;

  if (trimmed.toLowerCase().startsWith('file:')) {
    final uri = Uri.tryParse(trimmed.replaceAll('\\', '/'));
    if (uri == null || !uri.path.startsWith('/') || uri.userInfo.isNotEmpty || uri.hasPort) return null;
    try {
      final remote = uri.host.isNotEmpty && uri.host != 'localhost';
      final location = uri.replace(host: uri.host == 'localhost' ? '' : null, path: _stripPosition(uri.path));
      final file = location.removeFragment().toFilePath(windows: remote || _driveUri.hasMatch(uri.path));
      return _resolveLocalFile(file, root: root);
    } on UnsupportedError {
      return null;
    } on ArgumentError {
      return null;
    }
  }

  if (_scheme.hasMatch(trimmed) && !_windowsDrive.hasMatch(trimmed)) return null;

  final path = _stripPosition(trimmed);
  if (path.isEmpty || path.contains('\n') || path.contains('\r')) return null;
  if (path.contains('://')) return null;

  final looksLikePath = path.contains('/') || path.contains('\\') || _fileWithExt.hasMatch(path);
  if (!looksLikePath) return null;
  return resolvedIn(root, path);
}

/// Whether [text] inside inline code looks like a file path worth turning into a link into Files.
bool looksLikeFilePath(String text) {
  final trimmed = text.trim();
  if (trimmed.length < 2 || trimmed.length > 260) return false;
  if (trimmed.contains('\n') || trimmed.contains('\r') || RegExp(r'\s').hasMatch(trimmed)) return false;
  return resolveFileLink(trimmed) != null;
}

/// Distinct resolved file paths and the addresses that named them.
List<({String path, String address})> _toolFilePaths(ToolCall tool, {String? root}) {
  final seen = <String>{};
  final paths = <({String path, String address})>[];
  void add(String raw) {
    final resolved = resolveFileLink(raw, root: root);
    if (resolved != null && seen.add(resolved)) paths.add((path: resolved, address: raw));
  }

  for (final path in tool.changedPaths) {
    add(path);
  }
  for (final place in tool.locations) {
    add(place);
  }
  return paths;
}

/// Whether a share path needs its own approval. This is a text comparison because even a metadata request can contact the server.
bool _asksBeforeOpeningShare(String path, String? root) {
  if (!_shareStart.hasMatch(path)) return false;
  if (root == null || !_shareStart.hasMatch(root)) return true;
  // Avoid the Windows device namespace, aliases and traversal when granting the workspace exception.
  List<String>? parts(String value) {
    final names = value.substring(2).split(RegExp(r'[\\/]+')).where((part) => part.isNotEmpty).toList();
    if (names.length < 2 || names.any((part) => part.endsWith('.') || part.endsWith(' ') || part.contains(':') || part.contains('?'))) return null;
    return names.map((part) => part.toLowerCase()).toList();
  }
  final workspace = parts(root);
  final given = parts(path);
  if (workspace == null || given == null || given.length < workspace.length) return true;
  return !Iterable<int>.generate(workspace.length).every((index) => given[index] == workspace[index]);
}

/// Opens a path supplied by the agent, asking first before contacting any share outside the session's workspace.
Future<void> openAgentFile(BuildContext context, String address, String path, String? root, FutureOr<void> Function() open) async {
  if (_asksBeforeOpeningShare(path, root)) {
    final shown = _shareStart.hasMatch(address) || address.toLowerCase().startsWith('file:') ? address : path;
    final confirmed = await shell.showShellDialog<bool>(
      context,
      builder: (context) {
        final words = shell.ShellWords.of(context);
        return shell.ShellDialog(
          title: words.openAddressAsk,
          body: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
            Text.rich(TextSpan(text: showHidden(shown)), key: const Key('address'), textDirection: TextDirection.ltr),
            shell.CopyButton(shown, label: words.linkCopy),
          ]),
          actions: [
            TextButton(autofocus: true, onPressed: () => Navigator.of(context).pop(false), child: Text(words.cancel)),
            shell.HeldBack(child: FilledButton(onPressed: () => Navigator.of(context).pop(true), child: Text(words.open))),
          ],
        );
      },
    );
    if (confirmed != true || !context.mounted) return;
  }
  await open();
}

String? _decodeLink(String address) {
  try {
    return Uri.decodeComponent(address);
  } on FormatException {
    return null;
  } on ArgumentError {
    return null;
  }
}

/// Resolves a local file [path] that caney's reader already validated and percent-decoded once: strips a trailing line range or
/// `:line(:col)` and joins relative paths to [root] without decoding or trimming from the front again.
String? _resolveLocalFile(String path, {String? root}) {
  final stripped = _stripPosition(path);
  if (stripped.isEmpty || stripped.contains('\n') || stripped.contains('\r')) return null;
  return resolvedIn(root, stripped);
}

/// Renderers that turn file links and file-path code spans in agent replies, tool locations, and diff blocks into clicks that open the
/// file in Files (while showing external addresses before opening them and preserving Play/Copy buttons).
ChatRenderers filePathRenderers({
  required ValueChanged<String>? onOpenFile,
  String? root,
  ReplySpeaker? reader,
}) {
  final words = onOpenFile == null ? const <MarkdownWords>[] : _filePathWords;
  void open(BuildContext context, String address, String path) =>
      unawaited(openAgentFile(context, address, path, root, () => onOpenFile!(path)));
  final MarkdownFilePress? handleFile = onOpenFile == null
      ? null
      : (context, path, _) {
          final resolved = _resolveLocalFile(path, root: root);
          if (resolved != null) open(context, path, resolved);
        };
  final MarkdownLinkPress? handleLink = onOpenFile == null
      ? null
      : (context, address, _) {
          final inline = address.startsWith(_inlinePathScheme);
          final raw = inline ? _decodeLink(address.substring(_inlinePathScheme.length)) : _decodeLink(address);
          final resolved = raw == null ? null : resolveFileLink(raw, root: root);
          if (resolved != null) {
            open(context, raw!, resolved);
            return;
          }
          unawaited(shell.openAddressText(context, inline ? raw ?? address : address, mail: true));
        };

  Widget drawAgent(BuildContext context, ChatEntryData entry) {
    final markdown = AgentMarkdown(
      text: entry.text,
      words: words,
      code: markdownCode,
      picture: webPicture,
      followsAlso: onOpenFile == null ? null : _isRelativeFileLink,
      onFile: handleFile,
      // [openAgentFile] asks before anything looks at the other computer.
      onNetworkFile: handleFile,
      onTapLink: handleLink,
    );
    return agentReply(
      context,
      entry,
      markdown: markdown,
      play: reader != null && reader.available ? PlayReplyButton(reader: reader, replyKey: replyKey(entry.at), text: entry.text) : null,
    );
  }

  Widget drawTool(BuildContext context, ToolCall tool) => _ClickableToolCard(tool: tool, root: root, onOpenFile: onOpenFile);

  return ChatRenderers(
    entry: [
      (context, entry) => entry.role == MessageRole.agent ? drawAgent(context, entry) : null,
    ],
    tool: {
      if (onOpenFile != null) ...{
        'read': drawTool,
        'edit': drawTool,
        'delete': drawTool,
        'move': drawTool,
        'search': drawTool,
      },
    },
    block: [
      if (onOpenFile != null)
        (context, tool, block) {
          if (block is! ToolDiff) return null;
          final resolved = resolveFileLink(block.path, root: root) ?? resolvedIn(root, block.path);
          return _LinkedDiff(change: block, onOpen: () => open(context, block.path, resolved));
        },
    ],
  );
}

/// One list and top-level functions for every build: a growing answer is read from its last block on only while its [words] and
/// [followsAlso] stay the same objects.
final RegExp _inlineCodePathPattern = RegExp(r'[^\s\r\n]+');

String? _inlineCodePathAddress(Match match) {
  final text = match.group(0)!;
  if (!looksLikeFilePath(text)) return null;
  return text.contains('%') ? '$_inlinePathScheme${Uri.encodeComponent(text)}' : text;
}

final List<MarkdownWords> _filePathWords = [
  MarkdownWords(pattern: _inlineCodePathPattern, address: _inlineCodePathAddress, asCode: true),
];

bool _isRelativeFileLink(String address) =>
    resolveFileLink(address) != null || (!_scheme.hasMatch(address) && !address.startsWith('#') && address.contains('%'));

/// An edit under its path as a link into Files. The two texts are compared when they change, not at each build.
class _LinkedDiff extends StatefulWidget {
  const _LinkedDiff({required this.change, required this.onOpen});

  final ToolDiff change;
  final VoidCallback onOpen;

  @override
  State<_LinkedDiff> createState() => _LinkedDiffState();
}

class _LinkedDiffState extends State<_LinkedDiff> {
  late TextDiff _diff = _compare();

  TextDiff _compare() => compareTexts(widget.change.oldText ?? '', widget.change.newText, limits: toolDiffLimits);

  @override
  void didUpdateWidget(_LinkedDiff old) {
    super.didUpdateWidget(old);
    // A tool update can replace all its blocks while leaving this edit as it was.
    if (old.change.oldText != widget.change.oldText || old.change.newText != widget.change.newText) _diff = _compare();
  }

  @override
  Widget build(BuildContext context) {
    final path = widget.change.path;
    return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
      _FilePathLink(key: ValueKey('diff-file-link $path'), label: path, tooltip: 'Open $path in Files', onTap: widget.onOpen),
      const SizedBox(height: 4),
      DiffView.inline(
        diff: _diff,
        path: path,
        wrap: false,
        style: TextStyle(fontFamily: context.chatLook.codeFont, fontSize: 12, height: 1.35),
      ),
    ]);
  }
}

class _FilePathLink extends StatelessWidget {
  const _FilePathLink({super.key, required this.label, required this.tooltip, required this.onTap});

  final String label;
  final String tooltip;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final look = context.chatLook;
    return Tooltip(
      message: tooltip,
      child: InkWell(
        onTap: onTap,
        borderRadius: BorderRadius.circular(4),
        child: Text(
          label,
          style: TextStyle(
            fontFamily: look.codeFont,
            fontSize: 12,
            color: look.accent,
            decoration: TextDecoration.underline,
            decorationColor: look.accent,
          ),
        ),
      ),
    );
  }
}

class _ClickableToolCard extends StatelessWidget {
  const _ClickableToolCard({required this.tool, required this.root, required this.onOpenFile});

  final ToolCall tool;
  final String? root;
  final ValueChanged<String>? onOpenFile;

  @override
  Widget build(BuildContext context) {
    final paths = _toolFilePaths(tool, root: root);
    if (onOpenFile == null || paths.isEmpty) return ToolCard(tool: tool);

    final look = context.chatLook;
    final (statusIcon, statusColor, statusLabel) = switch (tool.status) {
      ToolStatus.pending => (Icons.schedule, look.muted, 'waiting'),
      ToolStatus.running => (Icons.autorenew, look.accent, 'running'),
      ToolStatus.done => (Icons.check_circle_outline, look.accent, 'done'),
      ToolStatus.failed => (Icons.error_outline, look.danger, 'failed'),
      ToolStatus.cancelled => (Icons.block, look.muted, 'cancelled'),
      ToolStatus.stopped => (Icons.stop_circle_outlined, look.muted, 'stopped'),
    };
    final hasDetail = tool.blocks.isNotEmpty || tool.locations.isNotEmpty;
    final firstPath = paths.first;
    final header = Row(children: [
      Icon(toolIcon(tool.kind), size: 18, color: look.muted),
      const SizedBox(width: 8),
      Expanded(child: Text(tool.title, maxLines: 2, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: look.bodySize - 1))),
      const SizedBox(width: 4),
      IconButton(
        key: ValueKey('tool-open-file ${firstPath.path}'),
        tooltip: 'Open in Files',
        icon: const Icon(Icons.open_in_new, size: 14),
        visualDensity: VisualDensity.compact,
        padding: EdgeInsets.zero,
        constraints: const BoxConstraints.tightFor(width: 24, height: 24),
        color: look.muted,
        onPressed: () => unawaited(openAgentFile(context, firstPath.address, firstPath.path, root, () => onOpenFile!(firstPath.path))),
      ),
      if (tool.status == ToolStatus.stopped) ...[
        Text('stopped', style: TextStyle(fontSize: look.bodySize - 2, color: look.muted)),
        const SizedBox(width: 4),
      ],
      Tooltip(message: statusLabel, child: Icon(statusIcon, size: 16, color: statusColor, semanticLabel: statusLabel)),
    ]);

    return Container(
      decoration: BoxDecoration(
        border: Border.all(color: look.muted.withValues(alpha: 0.3)),
        borderRadius: BorderRadius.circular(look.radius / 1.5),
      ),
      clipBehavior: Clip.antiAlias,
      child: !hasDetail
          ? Padding(padding: EdgeInsets.all(look.padding), child: header)
          : Theme(
              data: Theme.of(context).copyWith(dividerColor: Colors.transparent),
              child: ExpansionTile(
                key: ValueKey('${tool.id}-${tool.status == ToolStatus.failed}'),
                initiallyExpanded: tool.status == ToolStatus.failed,
                dense: true,
                tilePadding: EdgeInsets.symmetric(horizontal: look.padding),
                childrenPadding: EdgeInsets.fromLTRB(look.padding, 0, look.padding, look.padding),
                expandedCrossAxisAlignment: CrossAxisAlignment.stretch,
                title: header,
                children: [
                  for (final place in tool.locations)
                    Padding(
                      padding: const EdgeInsets.only(bottom: 4),
                      child: () {
                        final resolved = resolveFileLink(place, root: root);
                        if (resolved != null) {
                          return Align(
                            alignment: Alignment.centerLeft,
                            child: _FilePathLink(
                              key: ValueKey('tool-location-link $place'),
                              label: place,
                              tooltip: 'Open $place in Files',
                              onTap: () => unawaited(openAgentFile(context, place, resolved, root, () => onOpenFile!(resolved))),
                            ),
                          );
                        }
                        return Text(place, style: TextStyle(fontFamily: look.codeFont, fontSize: 12, color: look.muted));
                      }(),
                    ),
                  for (final block in tool.blocks) ToolBlockView(tool: tool, block: block),
                ],
              ),
            ),
    );
  }
}
