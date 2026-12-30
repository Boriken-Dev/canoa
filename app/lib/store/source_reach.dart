/// Whether what an install would fetch from answers (`store/source_check`), as an opened offer says it. It is a report beside the
/// Install button: the press installs whatever it found, and never waits for it.
library;

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../l10n/app_text.dart';

/// The host's answer of `store/source_check`.
final class SourceReach {
  const SourceReach(this.state, {this.source, this.detail, this.seconds});

  /// Null for an answer this app cannot read, or one with nothing to say.
  static SourceReach? parse(Object? answer) {
    if (answer is! Map) return null;
    final state = answer['state'];
    if (state is! String || !const ['reached', 'failed', 'no_answer'].contains(state)) return null;
    final source = answer['source'], detail = answer['detail'], seconds = answer['seconds'];
    return SourceReach(
      state,
      source: source is String ? source : null,
      detail: detail is String ? detail : null,
      seconds: seconds is int ? seconds : null,
    );
  }

  /// `reached`, `failed` or `no_answer`.
  final String state;

  /// The host and port asked.
  final String? source;

  /// Why it failed, in the host's words.
  final String? detail;

  /// How long was waited for no answer.
  final int? seconds;
}

/// Asks once, when the offer's page is opened, and says what was found. Nothing is drawn when there is nothing to say.
class SourceReachLine extends StatefulWidget {
  const SourceReachLine({super.key, required this.ask});

  final Future<SourceReach?> Function() ask;

  @override
  State<SourceReachLine> createState() => _SourceReachLineState();
}

class _SourceReachLineState extends State<SourceReachLine> {
  SourceReach? _found;
  bool _asking = true;

  @override
  void initState() {
    super.initState();
    unawaited(_ask());
  }

  Future<void> _ask() async {
    SourceReach? found;
    try {
      found = await widget.ask();
    } on Object {
      // A host that cannot say (an older one, a key that may not ask) leaves the page without the line.
    }
    if (mounted) {
      setState(() {
        _found = found;
        _asking = false;
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final found = _found;
    if (!_asking && found == null) return const SizedBox.shrink();
    final colors = Theme.of(context).colorScheme;
    final (icon, color, text) = switch (found) {
      null => (Icons.sync, colors.onSurfaceVariant, context.t('store.source_checking')),
      SourceReach(state: 'reached') => (Icons.check_circle_outline, colors.onSurfaceVariant, context.t('store.source_reached', {'source': found.source ?? ''})),
      SourceReach(state: 'no_answer') => (Icons.hourglass_empty, colors.error, context.t('store.source_silent', {'seconds': found.seconds ?? 5})),
      SourceReach(source: final source?) => (Icons.error_outline, colors.error, context.t('store.source_failed', {'source': source, 'why': found.detail ?? ''})),
      _ => (Icons.error_outline, colors.error, context.t('store.source_failed_unnamed', {'why': found.detail ?? ''})),
    };
    return Padding(
      padding: const EdgeInsets.only(top: 8),
      child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Padding(padding: const EdgeInsets.only(top: 2, right: 8), child: Icon(icon, size: 16, color: color)),
        Expanded(
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Text(text, key: const Key('source-reach'), style: TextStyle(color: color)),
            if (found != null && found.state != 'reached')
              Text(context.t('store.source_still'), key: const Key('source-reach-still'), style: TextStyle(color: colors.onSurfaceVariant)),
          ]),
        ),
      ]),
    );
  }
}
