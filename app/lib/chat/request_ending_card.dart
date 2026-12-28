/// What is said, where the card stood, of a request that ended without an answer anybody can be sure of.
library;

import 'dart:async';

import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' show ChatLookOf;
import 'package:material_ui/material_ui.dart';

import '../l10n/app_text.dart';
import '../session_store.dart';
import 'session_place.dart';

/// The banner of [session]'s last request that ended so. It says what happened once, to a screen reader too, takes no focus
/// from the composer, and sends nothing unless a button is pressed.
class RequestEndingCard extends StatefulWidget {
  const RequestEndingCard({super.key, required this.store, required this.session});

  final SessionStore store;
  final ChatSession session;

  @override
  State<RequestEndingCard> createState() => _RequestEndingCardState();
}

class _RequestEndingCardState extends State<RequestEndingCard> {
  bool _busy = false;
  String? _failed;

  Future<void> _run(Future<void> Function() act) async {
    setState(() {
      _busy = true;
      _failed = null;
    });
    try {
      await act();
    } on Object catch (error) {
      if (mounted) setState(() => _failed = '$error');
    }
    if (mounted) setState(() => _busy = false);
  }

  @override
  Widget build(BuildContext context) {
    final session = widget.session;
    final ending = session.ending;
    if (ending == null) return const SizedBox.shrink();
    final t = AppText.of(context);
    final theme = Theme.of(context);
    final look = context.chatLook;
    final act = switch (ending.tool) {
      'edit' || 'delete' || 'move' => 'edit',
      'execute' => 'execute',
      _ => 'other',
    };
    final words = switch (ending.kind) {
      EndingKind.withdrawn => t('ending.withdrawn', {'agent': ending.agent}),
      EndingKind.lostBefore => t('ending.lost_before.$act', {'host': sessionHost(t, session)}),
      EndingKind.lostSent => t('ending.lost_sent.$act'),
      EndingKind.timedOut => t('ending.timed_out', {'agent': ending.agent}),
    };
    final disconnected = session.status == SessionStatus.disconnected;
    // A conversation still working has no message to repeat: the agent is going on.
    final reconnect = disconnected ? widget.store.reconnect : null;
    final again = !disconnected && session.status == SessionStatus.connected;
    final failed = _failed;
    return Padding(
      padding: const EdgeInsets.fromLTRB(12, 4, 12, 4),
      child: Center(
        child: ConstrainedBox(
          constraints: BoxConstraints(maxWidth: look.messageWidth + 100),
          child: Card(
            key: const Key('request-ending'),
            margin: EdgeInsets.zero,
            child: Padding(
              padding: const EdgeInsets.all(14),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                mainAxisSize: MainAxisSize.min,
                children: [
                  Semantics(liveRegion: true, child: Text(words, key: const Key('request-ending-text'), style: theme.textTheme.bodyMedium)),
                  if (again)
                    Padding(
                      padding: const EdgeInsets.only(top: 4),
                      child: Text(t('ending.twice'), key: const Key('request-ending-twice'), style: theme.textTheme.bodySmall?.copyWith(color: look.muted)),
                    ),
                  if (failed != null)
                    Padding(
                      padding: const EdgeInsets.only(top: 4),
                      child: Text(failed, style: theme.textTheme.bodySmall?.copyWith(color: theme.colorScheme.error)),
                    ),
                  const SizedBox(height: 10),
                  Wrap(spacing: 8, runSpacing: 8, children: [
                    if (reconnect != null)
                      FilledButton(
                        key: const Key('request-ending-reconnect'),
                        onPressed: _busy ? null : () => unawaited(_run(() => reconnect(session))),
                        child: Text(t('ending.reconnect')),
                      ),
                    if (again)
                      FilledButton.tonal(
                        key: const Key('request-ending-again'),
                        onPressed: _busy ? null : () => unawaited(_run(() => widget.store.askAgain(session))),
                        child: Text(t('ending.ask_again')),
                      ),
                    TextButton(
                      key: const Key('request-ending-dismiss'),
                      onPressed: () => widget.store.dismissEnding(session),
                      child: Text(t('ending.dismiss')),
                    ),
                  ]),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
