import 'dart:async';

import 'package:coqui_acp_chat_ui/accounts.dart' show SealedSignInAsk;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' show SecretRequestCard;
import 'package:material_ui/material_ui.dart';

import '../accounts/accounts_host.dart' show openSealedAsk;
import '../acp/link_secret.dart' show LinkSecretIdentity;
import '../forms/draft_form.dart';
import '../chat/session_views.dart' show secretWords;
import '../l10n/app_text.dart';
import 'programs.dart' show ProgramAsk;

/// The question a job waits at, as a form. A question the host sealed (it carries the key made for it) is drawn by the card that
/// seals what is typed to that key, so a secret goes to the host and nowhere else and [onAnswer] gets `{sealed: reply}`; a question
/// with no key is drawn from its schema by [DraftForm] and answers `{values}`.
class JobQuestion extends StatefulWidget {
  const JobQuestion({super.key, required this.question, required this.onAnswer, required this.secrets, required this.agent});

  final ProgramAsk question;

  /// Gives the host the answer: the members of `store/job_answer`'s `answer`. Throws what the host refuses with.
  final Future<void> Function(Map<String, Object?> answer) onAnswer;

  /// What binds the host's sealed questions to this app: the link's secret, read once and kept.
  final Future<LinkSecretIdentity?> Function() secrets;

  /// Whose install asks, for the card's wording.
  final String agent;

  @override
  State<JobQuestion> createState() => _JobQuestionState();
}

class _JobQuestionState extends State<JobQuestion> {
  /// What the form starts with: each member's default, so what is shown chosen is what is answered.
  late final Map<String, Object?> _start = {
    for (final MapEntry(:key, :value) in widget.question.fields.entries)
      if (value['default'] != null) key: value['default'],
  };
  final _form = FormDraft();
  String? _problem;
  bool _sending = false;
  SealedSignInAsk? _sealed;
  bool _opened = false;

  @override
  void initState() {
    super.initState();
    unawaited(_open());
  }

  @override
  void dispose() {
    _form.dispose();
    super.dispose();
  }

  @override
  void didUpdateWidget(JobQuestion old) {
    super.didUpdateWidget(old);
    // The host makes the question a new key once the old one has run out; the form stays and is bound to the new one.
    if (old.question.sealing != widget.question.sealing) unawaited(_open());
  }

  Future<void> _open() async {
    final sealing = widget.question.sealing;
    if (sealing == null) return;
    final opened = await openSealedAsk(await widget.secrets(), sealing, () => DateTime.now().millisecondsSinceEpoch ~/ 1000);
    if (!mounted) return;
    setState(() {
      _sealed = opened;
      _opened = true;
    });
  }

  Future<void> _send(Map<String, Object?> answer) async {
    setState(() {
      _sending = true;
      _problem = null;
    });
    try {
      await widget.onAnswer(answer);
    } on Object catch (error) {
      if (mounted) setState(() => _problem = '$error');
    } finally {
      if (mounted) setState(() => _sending = false);
    }
  }

  Future<void> _submit() async {
    if (!_form.check()) {
      setState(() => _problem = context.t('form.fix'));
      return;
    }
    await _send({'values': _form.values()});
  }

  @override
  Widget build(BuildContext context) {
    final title = widget.question.title.isEmpty ? context.t('tasks.question_default') : widget.question.title;
    final problem = _problem == null
        ? null
        : Padding(
            padding: const EdgeInsets.only(top: 8),
            child: Text(_problem!, key: const Key('ask-problem'), style: TextStyle(color: Theme.of(context).colorScheme.error)),
          );
    if (widget.question.sealing != null) {
      final sealed = _sealed;
      return Column(key: const Key('job-question'), crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
        if (sealed != null)
          SecretRequestCard(
            key: ValueKey('job-ask ${sealed.request.context.requestId}'),
            request: sealed.request,
            environment: sealed.environment,
            agent: widget.agent,
            words: secretWords(AppText.of(context)),
            onReply: (reply) => unawaited(_send({'sealed': reply.toJson()})),
          )
        else if (_opened)
          Text(context.t('tasks.cannot_seal'), key: const Key('job-cannot-seal'), style: TextStyle(color: Theme.of(context).colorScheme.error))
        else
          const LinearProgressIndicator(),
        ?problem,
      ]);
    }
    return Column(key: const Key('job-question'), crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
      Text(title, style: Theme.of(context).textTheme.titleSmall),
      const SizedBox(height: 8),
      DraftForm(
        draft: _form,
        schema: widget.question.schema,
        values: _start,
        onEnter: () => _submit(),
        onChanged: (_) {
          if (_problem != null) setState(() => _problem = null);
        },
      ),
      ?problem,
      Align(
        alignment: Alignment.centerRight,
        child: FilledButton(key: const Key('ask-submit'), onPressed: _sending ? null : () => _submit(), child: Text(context.t('tasks.answer'))),
      ),
    ]);
  }
}
