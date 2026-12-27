/// What an ask refers to, opened where the ask is read: a file's start, an address in full, or the name as it was given. The names
/// are the agent's words, so nothing opens until the person asks, and what is opened is shown as it is spelled.
library;

import 'dart:convert';

import 'package:canoa_client/asks/ask.dart';
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' show ChatLookOf, CopyButton;
import 'package:material_ui/material_ui.dart';

import '../files/viewers/text_viewer.dart' show visibleText;
import '../l10n/app_text.dart';
import '../open_address.dart';
import '../served/host_files.dart' show HostFileRead;
import '../theme/look.dart';
import 'asks_feature.dart';

/// The bytes of a file a reference shows, at most.
const referenceBytes = 32 * 1024;

/// The address a reference is, when it is a page's.
Uri? referenceAddress(String reference) {
  final uri = Uri.tryParse(reference.trim());
  return uri != null && (uri.scheme == 'http' || uri.scheme == 'https') && uri.host.isNotEmpty ? uri : null;
}

/// The path on the host a reference names, when it reads as a file: a full path, or one under [workspace]. A line and column
/// written after it are left off. Null for a name that is no file.
String? referencePath(String reference, String workspace) {
  final path = reference.trim().replaceFirst(RegExp(r'(?::\d+){1,2}$'), '');
  if (path.isEmpty || path.contains('\n') || path.contains('://')) return null;
  if (RegExp(r'^(?:[A-Za-z]:[\\/]|/|\\\\)').hasMatch(path)) return path;
  final named = path.contains('/') || path.contains(r'\') || RegExp(r'\.[A-Za-z0-9]{1,8}$').hasMatch(path);
  return named && workspace.isNotEmpty ? '${workspace.replaceFirst(RegExp(r'/$'), '')}/$path' : null;
}

class AskReferences extends StatefulWidget {
  const AskReferences({super.key, required this.ask, required this.actions});

  final Ask ask;
  final AsksActions actions;

  @override
  State<AskReferences> createState() => _AskReferencesState();
}

class _AskReferencesState extends State<AskReferences> {
  String? _open;
  Future<HostFileRead>? _file;

  void _toggle(String reference) {
    setState(() {
      _open = _open == reference ? null : reference;
      final read = widget.actions.readFile;
      final path = _open == null || referenceAddress(reference) != null ? null : referencePath(reference, widget.ask.workspace);
      // A failure is shown by the view that waits for it.
      _file = path == null || read == null ? null : (read(path)..ignore());
    });
  }

  @override
  Widget build(BuildContext context) {
    final open = _open;
    return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
      Wrap(spacing: 8, runSpacing: 4, children: [
        for (final (index, reference) in widget.ask.references.indexed)
          ActionChip(
            key: Key('ask-reference-${widget.ask.id}-$index'),
            avatar: Icon(
              referenceAddress(reference) != null
                  ? Icons.link
                  : referencePath(reference, widget.ask.workspace) != null
                  ? Icons.description_outlined
                  : Icons.label_outline,
              size: 18,
            ),
            label: Text(reference, overflow: TextOverflow.ellipsis),
            tooltip: reference,
            onPressed: () => _toggle(reference),
          ),
      ]),
      if (open != null && widget.ask.references.contains(open))
        Padding(padding: const EdgeInsets.only(top: 6), child: _panel(context, open)),
    ]);
  }

  Widget _frame(BuildContext context, List<Widget> children) {
    final look = context.chatLook;
    return Container(
      key: Key('ask-reference-open-${widget.ask.id}'),
      width: double.infinity,
      padding: const EdgeInsets.all(10),
      decoration: BoxDecoration(border: Border.all(color: look.border), borderRadius: BorderRadius.circular(8)),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: children),
    );
  }

  Widget _panel(BuildContext context, String reference) {
    final look = context.chatLook;
    final muted = TextStyle(color: look.muted, fontSize: 13);
    final address = referenceAddress(reference);
    if (address != null) {
      return _frame(context, [
        SelectableText(visibleText(reference)),
        Wrap(spacing: 8, children: [
          CopyButton(text: reference, tooltip: context.t('asks.reference.copy')),
          TextButton.icon(
            onPressed: () => openAddress(context, address),
            icon: const Icon(Icons.open_in_new, size: 18),
            label: Text(context.t('asks.reference.open_address')),
          ),
        ]),
      ]);
    }
    final path = referencePath(reference, widget.ask.workspace);
    if (path == null) return _frame(context, [SelectableText(visibleText(reference)), Text(context.t('asks.reference.name'), style: muted)]);
    final file = _file;
    if (file == null) return _frame(context, [SelectableText(visibleText(path)), Text(context.t('asks.reference.no_files'), style: muted)]);
    return _frame(context, [
      Text(visibleText(path), style: muted),
      const SizedBox(height: 6),
      FutureBuilder<HostFileRead>(
        future: file,
        builder: (context, read) {
          if (read.hasError) return Text(context.t('asks.reference.unreadable', {'why': read.error}));
          final data = read.data;
          if (data == null) return LinearProgressIndicator(semanticsLabel: context.t('asks.reference.loading', {'name': reference}));
          final bytes = data.bytes;
          if (data.kind != 'text' || bytes == null) return Text(context.t('asks.reference.unreadable', {'why': data.mime ?? data.kind}));
          return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            ConstrainedBox(
              constraints: const BoxConstraints(maxHeight: 260),
              child: SingleChildScrollView(
                child: SelectableText(
                  visibleText(utf8.decode(bytes, allowMalformed: true)),
                  style: const TextStyle(fontFamily: CanoaLook.monospaceFont, fontSize: 12),
                ),
              ),
            ),
            if (data.truncated) Text(context.t('asks.reference.cut'), style: muted),
          ]);
        },
      ),
    ]);
  }
}
