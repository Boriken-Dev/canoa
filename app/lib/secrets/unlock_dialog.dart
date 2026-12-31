import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' show SecretRequestCard;
import 'package:material_ui/material_ui.dart';

import '../brand.dart';
import '../chat/session_views.dart' show secretWords;
import '../l10n/app_text.dart';
import 'secrets_controller.dart';
import 'secrets_host.dart';

/// Unlocks a vault that can be locked. The host opens it with what it holds (the secret another vault gives, or the password typed
/// before); when it holds nothing it asks for the password in a form only this app and the host can read, and the answer is kept as
/// the person chooses there. A vault that asks for its password in a prompt of its own is waited for.
class UnlockDialog extends StatefulWidget {
  const UnlockDialog({super.key, required this.controller, required this.entry});

  final SecretsController controller;
  final SecretEntry entry;

  @override
  State<UnlockDialog> createState() => _UnlockDialogState();
}

class _UnlockDialogState extends State<UnlockDialog> {
  late final SecretSet _run;

  @override
  void initState() {
    super.initState();
    _run = widget.controller.unlock(provider: widget.entry.name)..addListener(_changed);
  }

  void _changed() {
    if (mounted) setState(() {});
  }

  @override
  void dispose() {
    _run.removeListener(_changed);
    if (_run.running) _run.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final run = _run;
    final asking = run.asking;
    final scheme = Theme.of(context).colorScheme;
    return AlertDialog(
      key: const Key('secret-unlock-dialog'),
      title: Text(context.t((widget.entry.lock?.makesStore ?? false) ? 'secrets.lock.make_title' : 'secrets.lock.title', {'name': widget.entry.name})),
      content: SizedBox(
        width: 420,
        child: SingleChildScrollView(
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            if (asking != null)
              SecretRequestCard(
                key: ValueKey('secret-unlock-ask ${asking.request.context.requestId}'),
                request: asking.request,
                environment: asking.environment,
                agent: Brand.name,
                words: secretWords(AppText.of(context)),
                onReply: run.answer,
              ),
            if (run.running && asking == null)
              Wrap(crossAxisAlignment: WrapCrossAlignment.center, children: [
                const SizedBox(width: 16, height: 16, child: CircularProgressIndicator(strokeWidth: 2)),
                const SizedBox(width: 12),
                Text(context.t('secrets.lock.waiting')),
              ]),
            if (run.done) SelectableText(context.t('secrets.lock.done'), key: const Key('secret-unlock-done')),
            if (run.cancelled) SelectableText(context.t('secrets.lock.cancelled'), key: const Key('secret-unlock-cancelled')),
            if (run.problem case final problem?)
              SelectableText(context.t('secrets.lock.failed', {'why': problem}), key: const Key('secret-unlock-failed'), style: TextStyle(color: scheme.error)),
          ]),
        ),
      ),
      actions: [
        if (run.running)
          TextButton(
            key: const Key('secret-unlock-cancel'),
            onPressed: () {
              run.cancel();
              Navigator.pop(context);
            },
            child: Text(context.t('secrets.lock.cancel')),
          )
        else
          FilledButton(key: const Key('secret-unlock-close'), onPressed: () => Navigator.pop(context), child: Text(context.t('secrets.lock.close'))),
      ],
    );
  }
}
