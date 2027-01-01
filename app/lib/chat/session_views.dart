import 'dart:async';
import 'dart:math' as math;

import 'package:caney/shell.dart' show NoticeKind, ShellNotices;
import 'package:coqui_acp/coqui_acp.dart' show AcpPermissionOption, AcpSessionInfo, AcpSessionPage;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart';
import 'package:flutter/foundation.dart' show TargetPlatform, defaultTargetPlatform;
import 'package:flutter/rendering.dart' show RenderFlex, RenderProxyBox;
import 'package:material_ui/material_ui.dart';

import '../brand.dart';
import '../l10n/app_text.dart';
import '../l10n/base_text.dart' show baseLanguage;
import '../forms/form_dialog.dart';
import '../highlight/highlighted.dart';
import '../permissions/permission_rules.dart' show CommandSubject, McpSubject, PathSubject, RuleSubject;
import '../selectable.dart';
import '../session_store.dart';
import '../theme/look.dart';
import 'remember_dialog.dart';
import 'session_place.dart';
import 'web_picture.dart';

/// What Canoa calls itself in the sentences of the package's cards.
const String appName = Brand.name;

/// A session's entries as the transcript reads them.
extension SessionEntries on ChatSession {
  List<ChatEntryData> get entries => [for (final message in messages) ModelEntry(message)];
}

/// The keys that answer a card from anywhere in the window (`chord` in main.dart binds them), as this platform writes them.
Map<String, String> get answerKeys {
  final mac = defaultTargetPlatform == TargetPlatform.macOS || defaultTargetPlatform == TargetPlatform.iOS;
  return mac ? const {'reject_once': '\u2318\u21E7R', 'allow_once': '\u2318\u21E7A'} : const {'reject_once': 'Ctrl+Shift+R', 'allow_once': 'Ctrl+Shift+A'};
}

/// The words of the secret card in the person's language.
SecretWords secretWords(AppText t) => _SecretText(t);

final class _SecretText extends SecretWords {
  const _SecretText(this._t);

  final AppText _t;

  @override
  String get unnamedAgent => _t('secret_card.unnamed_agent');

  @override
  String get asks => _t('secret_card.asks');

  @override
  String get unnamed => _t('secret_card.unnamed');

  @override
  String get note => _t('secret_card.note');

  @override
  String get sealed => _t('secret_card.sealed');

  @override
  String get seen => _t('secret_card.seen');

  @override
  String get choose => _t('secret_card.choose');

  @override
  String get cancel => _t('secret_card.cancel');

  @override
  String get decline => _t('secret_card.decline');

  @override
  String get send => _t('secret_card.send');

  @override
  String get paste => _t('secret_card.paste');

  @override
  String get show => _t('secret_card.show');

  @override
  String get hide => _t('secret_card.hide');

  @override
  String get nothingToPaste => _t('secret_card.nothing_to_paste');

  @override
  String get answered => _t('secret_card.answered');

  @override
  String get unverified => _t('secret_card.unverified');

  @override
  String get sealFailed => _t('secret_card.seal_failed');

  @override
  String get answerDoesNotFit => _t('secret_card.answer_does_not_fit');

  @override
  String get noType => _t('secret_card.no_type');

  @override
  String get offersToShow => _t('secret_card.offers_to_show');

  @override
  String get beforeShowing => _t('secret_card.before_showing');

  @override
  String get waitingForValues => _t('secret_card.waiting_for_values');

  @override
  String get valuesShown => _t('secret_card.values_shown');

  @override
  String get valuesCleared => _t('secret_card.values_cleared');

  @override
  String get valuesUnverified => _t('secret_card.values_unverified');

  @override
  String get notGiven => _t('secret_card.not_given');

  @override
  String get copy => _t('secret_card.copy');

  @override
  String get copied => _t('secret_card.copied');

  @override
  String get done => _t('secret_card.done');

  @override
  String get close => _t('secret_card.close');

  @override
  String moreAfter(int more) => _t('secret_card.more_after', {'more': '$more'});

  @override
  String required(String label) => _t('secret_card.required', {'label': label});

  @override
  String doesNotFit(String label) => _t('secret_card.does_not_fit', {'label': label});

  @override
  String notANumber(String label) => _t('secret_card.not_a_number', {'label': label});

  @override
  String unanswerable(String label) => _t('secret_card.unanswerable', {'label': label});

  @override
  String unsupported(String host, String type) => _t('secret_card.unsupported', {'host': host, 'type': type});
}

/// The words of the permission card in the person's language. In English the question is the package's own, which reads what the tool
/// does out of its title ("Allow Claude to edit src/calc.js?").
PermissionWords permissionWords(AppText t) => PermissionWords(
  needsInput: t('permission.needs_input'),
  question: t.language == baseLanguage
      ? const PermissionWords().question
      : (agent, title) => title.trim().isEmpty
            ? t('permission.question_none', {'agent': agent})
            : t('permission.question', {'agent': agent, 'title': title.trim()}),
  unnamedAgent: t('permission.unnamed_agent'),
  allowOnce: t('permission.allow_once'),
  allowAlways: t('permission.allow_always'),
  deny: t('permission.deny'),
  neverAllow: t('permission.never_allow'),
  answer: t('permission.answer'),
  moreChoices: t('permission.more_choices'),
  agentKeeps: (agent, host) => t('permission.agent_keeps', {'agent': agent, 'host': host}),
  onceReach: t('permission.once_reach'),
  sending: t('permission.sending'),
  refused: (agent) => t('permission.refused', {'agent': agent}),
  position: (place, total) => t('permission.position', {'place': place, 'total': total}),
  noAnswer: (host) => t('permission.no_answer', {'host': host}),
  cancelRequest: t('permission.cancel_request'),
  bypassForPerson: t('permission.bypass_for_person'),
  bypassAllowOnly: t('permission.bypass_allow_only'),
  proposedText: t('permission.proposed_text'),
  emptyProposedText: t('permission.proposed_empty'),
  changeCount: (shown, leftOut) => leftOut == 0
      ? t('permission.changes', {'count': shown})
      : t('permission.changes_shown', {'shown': shown, 'total': shown + leftOut, 'left': leftOut}),
);

/// Tells a card its answer was not taken.
class _Refusal extends ChangeNotifier {
  void tell() => notifyListeners();
}

/// What an agent is waiting on in [session], drawn as the one place that draws it: the conversation, a child thread, the side chat
/// and a window of the conversation's own all use this, so they say the same words and answer the same way. Allow once is the filled
/// answer beside Deny; "Always allow here", where a folder is known, and the agent's lasting answers are rows under More choices. A
/// plan or a question for the person keeps its own card. The package draws the card; the rules are Canoa's.
class SessionPermissionCard extends StatefulWidget {
  const SessionPermissionCard({
    super.key,
    required this.store,
    required this.session,
    this.question,
    this.by = ownerClient,
    this.answer,
    this.cancel,
    this.keyHints = true,
  });

  final SessionStore store;
  final ChatSession session;

  /// The request to draw: the session's oldest when null.
  final PermissionQuestion? question;

  /// The client an answer goes by.
  final String by;

  /// How an answer is given and whether it was taken; the store's by [by] when null. A window gives its own, which may refuse.
  final bool Function(AcpPermissionOption option)? answer;
  final bool Function()? cancel;

  /// Whether the keys that answer from anywhere in the window are shown: where none is bound, they are not.
  final bool keyHints;

  @override
  State<SessionPermissionCard> createState() => _SessionPermissionCardState();
}

class _SessionPermissionCardState extends State<SessionPermissionCard> {
  final _refusal = _Refusal();
  final _scroll = ScrollController();
  Object? _shownFor;

  @override
  void dispose() {
    _scroll.dispose();
    _refusal.dispose();
    super.dispose();
  }

  /// Gives [option] as the answer to [question]; when the request is still waiting after the answer was not taken, the card says so.
  bool _take(PermissionQuestion question, bool Function() give) {
    var taken = false;
    try {
      taken = give();
    } on StateError {
      taken = false;
    }
    if (!taken && question.isOpen) scheduleMicrotask(() => mounted ? _refusal.tell() : null);
    return taken;
  }

  /// What the lasting row says it allows, in the folder it is for.
  String _reach(AppText t, RuleSubject subject, String folder) {
    final what = switch (subject) {
      CommandSubject(:final command) => t('permission.lasting_command', {'value': _clip(command)}),
      PathSubject(:final path) => t('permission.lasting_path', {'value': _clip(path)}),
      McpSubject(:final server, :final tool) => t('permission.lasting_tool', {'tool': tool, 'server': server}),
    };
    return t('permission.lasting_reach', {'what': what, 'folder': folder});
  }

  static String _clip(String text) {
    final line = text.trim().replaceAll(RegExp(r'\s+'), ' ');
    return line.length <= 160 ? line : '${line.substring(0, 159)}…';
  }

  @override
  Widget build(BuildContext context) {
    final store = widget.store, session = widget.session;
    final question = widget.question ?? session.pendingPermissions.first;
    final small = Theme.of(context).textTheme.labelSmall;
    final t = AppText.of(context);
    final folder = session.cwd ?? '';
    final subject = question.subject;
    final task = question.task;
    final agent = task == null ? session.agent : (shortLine(task.source) ?? session.agent);
    final isPlan = question.forPerson && question.changes.isEmpty && question.changesLeftOut == 0 && (question.detail?.trim().isNotEmpty ?? false);
    // The store answers what the session asks first now, which may be another request than the one drawn: one taken back in the moment
    // of the press is not answered through the one behind it.
    bool drawn() => session.pendingPermissions.firstOrNull?.id == question.id;
    final giveAnswer = widget.answer ?? (option) => drawn() && store.choosePermission(session, option, by: widget.by);
    final giveCancel = widget.cancel ?? () => drawn() && store.cancelPermission(session, by: widget.by);
    final hints = widget.keyHints ? answerKeys : const <String, String>{};
    if (isPlan) {
      final card = _PlanApprovalCard(
        agent: agent,
        title: question.title,
        reason: question.reason,
        planMarkdown: question.detail!,
        options: question.options,
        more: session.pendingPermissions.length - 1,
        answerHints: hints,
        onChoose: (option) => giveAnswer(option),
        onCancel: () => giveCancel(),
        notes: [
          if (task != null)
            Text(
              t('permission.asked_by_task', {'title': task.title, 'source': task.source}),
              key: const Key('task-asks'),
              style: small,
            ),
          if (task == null) ..._childAsks(t, question, small),
        ],
      );
      return Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        _PlaceLine(session: session),
        card,
      ]);
    }
    // What is asked is what the person answers for, so a change of some lines is read without scrolling. The card takes what it needs, and
    // no more than a share of the column it is in (which has the keyboard already taken out), so the
    // conversation above and the composer under it keep their places. What is asked scrolls inside the card past its share and the
    // answers stay under it; where even that does not fit (a phone with the keyboard open) the card scrolls as a whole, from its foot,
    // so the answers are what shows.
    final media = MediaQuery.of(context);
    return _ShareOfColumn(
      share: 0.62,
      least: 110,
      // Where there is room, the line over the card is the conversation's to give up, not the change's.
      head: _PlaceLine.height(context),
      headFrom: _PlaceLine.from,
      // The column's height changes with the window and the keyboard, which this is drawn again for.
      window: Object.hash(media.size, media.viewInsets, media.textScaler),
      child: LayoutBuilder(
        builder: (context, space) {
          _showAnswers(context, question, space.maxHeight);
          final line = _PlaceLine.height(context);
          // A card with little room keeps all of it for what is asked and its answers.
          final placed = space.maxHeight >= _PlaceLine.from + line;
          return SingleChildScrollView(
          key: const Key('permission-scroll'),
          controller: _scroll,
          child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
            if (placed) _PlaceLine(session: session),
            _card(context, t, question, subject, folder, task, agent, hints,
                space.maxHeight - (placed ? line : 0) + _spared(context, space.maxWidth), giveAnswer, giveCancel),
          ]),
          );
        },
      ),
    );
  }

  /// The line that names a built-in subagent, when the conversation has heard of it and the question is not a task's.
  static List<Widget> _childAsks(AppText t, PermissionQuestion question, TextStyle? small) {
    final child = question.child;
    if (child == null) return const [];
    final title = child.title?.trim();
    final name = title == null || title.isEmpty ? child.id : title;
    return [
      Text(
        t('permission.asked_by_child', {'name': name}),
        key: const Key('child-asks'),
        style: small,
      ),
    ];
  }

  /// The card keeps room for its answers in two rows, one above the other; where it is wide enough they stand in one, and the other row's
  /// height is given to what is asked.
  static double _spared(BuildContext context, double width) =>
      width >= PermissionCard.hintsFrom && MediaQuery.textScalerOf(context).scale(10) <= 12 ? 44 : 0;

  /// When the room is less than the card, the answers are what the person came for: they are scrolled into view once for each
  /// request and room, and the person scrolls from there.
  void _showAnswers(BuildContext context, Object request, double room) {
    final seen = (request, room);
    if (_shownFor == seen) return;
    _shownFor = seen;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !_scroll.hasClients) return;
      final answers = <Element>[];
      void look(Element element) {
        final key = element.widget.key;
        if (key == const Key('permission-primary') || key == const Key('permission-deny') || (key is ValueKey<String> && key.value.startsWith('answer-'))) {
          answers.add(element);
          return;
        }
        element.visitChildren(look);
      }
      (context as Element).visitChildren(look);
      // The one the person reaches for first is brought in last, so it is the one that stays when both do not fit.
      for (final answer in answers.reversed) {
        unawaited(Scrollable.ensureVisible(answer, alignmentPolicy: ScrollPositionAlignmentPolicy.keepVisibleAtEnd).catchError((_) {}));
      }
    });
  }

  PermissionCard _card(
    BuildContext context,
    AppText t,
    PermissionQuestion question,
    RuleSubject? subject,
    String folder,
    DelegateTask? task,
    String agent,
    Map<String, String> hints,
    double room,
    bool Function(AcpPermissionOption option) giveAnswer,
    bool Function() giveCancel,
  ) {
    final store = widget.store, session = widget.session;
    final small = Theme.of(context).textTheme.labelSmall;
    return PermissionCard(
      layout: PermissionLayout.onceFirst,
      request: question,
      words: permissionWords(t),
      agent: agent,
      title: question.title,
      reason: question.reason,
      detail: question.detail,
      changes: question.changes,
      changesLeftOut: question.changesLeftOut,
      options: question.options,
      bypassPassed: question.bypassPassed,
      forPerson: question.forPerson,
      more: session.pendingPermissions.length - 1,
      host: appName,
      answerHints: hints,
      // Where a Deny stops the turn the card says so; a subagent's request it does not stop.
      denyLabel: store.refusalStops(session, question) ? t('permission.deny_and_stop') : t('permission.deny'),
      refused: _refusal,
      availableHeight: room,
      askedShare: 0.9,
      onChoose: (option) => _take(question, () => giveAnswer(option)),
      onCancel: () => _take(question, giveCancel),
      notes: [
        if (task != null)
          Text(
            t('permission.asked_by_task_only', {'title': task.title, 'source': task.source}),
            key: const Key('task-asks'),
            style: small,
          ),
        if (task == null) ..._childAsks(t, question, small),
      ],
      lasting: [
        if (subject != null && folder.isNotEmpty)
          LastingAnswer(
            label: t('permission.lasting'),
            reach: _reach(t, subject, folder),
            onPressed: () async =>
                await showFormDialog<bool>(
                  context,
                  builder: (_, guard) => RememberDialog(store: store, session: session, question: question, guard: guard, by: widget.by),
                ) ??
                false,
          ),
      ],
    );
  }
}

/// The head of the card: the folder the request is about and the computer it is on.
class _PlaceLine extends StatelessWidget {
  const _PlaceLine({required this.session});

  final ChatSession session;

  /// The least room a card keeps, without this line, for the line to be shown over it.
  static const double from = 300;

  /// What it takes of the card's room.
  static double height(BuildContext context) => 6 + MediaQuery.textScalerOf(context).scale(12) * 1.4;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final look = context.chatLook;
    final folder = sessionFolder(session);
    final text = [?folder, sessionHost(AppText.of(context), session)].join(' · ');
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 6, 16, 0),
      child: Tooltip(
        message: session.cwd ?? text,
        child: Row(key: const Key('permission-place'), children: [
          Icon(folder == null ? Icons.computer : Icons.folder_outlined, size: 14, color: look.muted),
          const SizedBox(width: 6),
          Expanded(
            child: Text(text, maxLines: 1, overflow: TextOverflow.ellipsis, style: theme.textTheme.labelMedium?.copyWith(color: look.muted)),
          ),
        ]),
      ),
    );
  }
}

/// [child] at its own height, but no taller than [share] of the height of the column it is a child of, and no shorter a limit than
/// [least]. It must be a direct child of a `Column`.
class _ShareOfColumn extends SingleChildRenderObjectWidget {
  const _ShareOfColumn({required this.share, required this.least, required this.head, required this.headFrom, required this.window, required super.child});

  /// [head] is added to a share of at least [headFrom].
  final double share, least, head, headFrom;
  final int window;

  @override
  RenderObject createRenderObject(BuildContext context) => _RenderShareOfColumn(share, least, head, headFrom);

  @override
  void updateRenderObject(BuildContext context, _RenderShareOfColumn renderObject) {
    renderObject
      ..share = share
      ..least = least
      ..head = head
      ..markNeedsLayout();
  }
}

class _RenderShareOfColumn extends RenderProxyBox {
  _RenderShareOfColumn(this._share, this._least, this._head, this._headFrom);

  double _share, _least, _head;
  final double _headFrom;

  set head(double value) {
    if (value == _head) return;
    _head = value;
    markNeedsLayout();
  }

  set share(double value) {
    if (value == _share) return;
    _share = value;
    markNeedsLayout();
  }

  set least(double value) {
    if (value == _least) return;
    _least = value;
    markNeedsLayout();
  }

  @override
  void performLayout() {
    final column = parent is RenderFlex ? (parent! as RenderFlex).constraints : null;
    var room = double.infinity;
    if (column != null && column.hasBoundedHeight) {
      final shared = column.maxHeight * _share;
      final cap = math.max(_least, shared >= _headFrom ? shared + _head : shared);
      // The conversation keeps a few lines above the card when the rest allows it; when it does not, the card has what is left.
      room = math.max(math.min(_least, column.maxHeight), math.min(cap, column.maxHeight - _above));
    }
    final inner = constraints.copyWith(maxHeight: math.min(constraints.maxHeight, math.max(0, room)));
    child!.layout(inner, parentUsesSize: true);
    size = constraints.constrain(child!.size);
  }

  /// The height kept for the conversation above the card.
  static const double _above = 60;
}

/// Renders a plan awaiting person approval with Markdown formatting, a generous scroll height cap (420 px), and plan-worded actions.
class _PlanApprovalCard extends StatelessWidget {
  const _PlanApprovalCard({
    required this.agent,
    required this.title,
    required this.planMarkdown,
    required this.options,
    required this.onChoose,
    this.reason,
    this.more = 0,
    this.answerHints = const {},
    this.onCancel,
    this.notes = const [],
  });

  static const double maxPlanHeight = 420;

  final String agent;
  final String title;
  final String? reason;
  final String planMarkdown;
  final List<AcpPermissionOption> options;
  final ValueChanged<AcpPermissionOption> onChoose;
  final int more;
  final Map<String, String> answerHints;
  final VoidCallback? onCancel;
  final List<Widget> notes;

  static String _labelFor(AcpPermissionOption option) {
    final lower = option.name.toLowerCase();
    if (option.kind.startsWith('allow') && (lower == 'allow' || lower == 'allow once' || lower == 'yes' || lower == 'approve')) {
      return 'Approve plan';
    }
    if (option.rejects && (lower == 'deny' || lower == 'no' || lower == 'reject' || lower == 'reject once')) {
      return 'Keep editing';
    }
    return shortLine(option.name) ?? option.kind;
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final look = context.chatLook;
    final allow = options.where((option) => option.kind.startsWith('allow')).firstOrNull;
    final deny = options.where((option) => option.rejects).firstOrNull;
    return Padding(
      padding: const EdgeInsets.fromLTRB(12, 4, 12, 4),
      child: Center(
        child: ConstrainedBox(
          constraints: BoxConstraints(maxWidth: look.messageWidth + 100),
          child: Card(
            key: const Key('permission-card'),
            child: Padding(
              padding: const EdgeInsets.all(14),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                mainAxisSize: MainAxisSize.min,
                children: [
                  Row(children: [
                    const Chip(key: Key('needs-input'), label: Text('Plan approval'), visualDensity: VisualDensity.compact),
                    const SizedBox(width: 8),
                    Expanded(child: Text(title, style: theme.textTheme.titleSmall)),
                    if (more > 0) Text('+$more more', style: theme.textTheme.labelSmall),
                  ]),
                  if (reason != null && reason!.trim().isNotEmpty)
                    Padding(padding: const EdgeInsets.only(top: 4), child: Text(reason!, style: theme.textTheme.bodySmall)),
                  const SizedBox(height: 8),
                  Container(
                    key: const Key('permission-detail'),
                    constraints: const BoxConstraints(maxHeight: maxPlanHeight),
                    decoration: BoxDecoration(
                      color: look.code,
                      borderRadius: BorderRadius.circular(8),
                      border: Border.all(color: look.border),
                    ),
                    padding: const EdgeInsets.all(12),
                    child: SingleChildScrollView(child: AgentMarkdown(text: planMarkdown, code: markdownCode, picture: webPicture)),
                  ),
                  if (notes.isNotEmpty) ...[const SizedBox(height: 8), ...notes],
                  const SizedBox(height: 10),
                  Wrap(spacing: 8, runSpacing: 8, children: [
                    if (allow != null)
                      FilledButton(
                        key: Key('answer-${allow.kind}'),
                        onPressed: () => onChoose(allow),
                        child: Text([
                          _labelFor(allow),
                          if (answerHints[allow.kind] case final hint?) '($hint)',
                        ].join(' ')),
                      ),
                    if (deny != null)
                      OutlinedButton(
                        key: Key('answer-${deny.kind}'),
                        onPressed: () => onChoose(deny),
                        child: Text([
                          _labelFor(deny),
                          if (answerHints[deny.kind] case final hint?) '($hint)',
                        ].join(' ')),
                      ),
                    for (final extra in options)
                      if (extra != allow && extra != deny)
                        TextButton(
                          key: Key('answer-${extra.kind}'),
                          onPressed: () => onChoose(extra),
                          child: Text(_labelFor(extra)),
                        ),
                    if (options.isEmpty && onCancel != null)
                      OutlinedButton(onPressed: onCancel, child: const Text('Dismiss')),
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

/// What the person is offered when the account [session] runs on has run out: a line saying so and a button for each account that
/// could take the conversation. Nothing moves until one is pressed.
class SessionAccountOffer extends StatelessWidget {
  const SessionAccountOffer({super.key, required this.store, required this.session});

  final SessionStore store;
  final ChatSession session;

  @override
  Widget build(BuildContext context) {
    final offer = session.accountOffer;
    if (offer == null) return const SizedBox.shrink();
    final look = context.chatLook;
    return Padding(
      padding: const EdgeInsets.fromLTRB(12, 4, 12, 4),
      child: Center(
        child: ConstrainedBox(
          constraints: BoxConstraints(maxWidth: look.messageWidth + 100),
          child: Container(
            key: const Key('account-offer'),
            padding: const EdgeInsets.all(12),
            decoration: BoxDecoration(
              border: Border.all(color: look.muted.withValues(alpha: 0.35)),
              borderRadius: BorderRadius.circular(look.radius),
            ),
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              Text(
                'Account ${offer.account.isEmpty ? "this machine's login" : offer.account} has run out${offer.left == null ? '' : ' (${offer.left})'}. Move this conversation to another account?',
                key: const Key('account-offer-text'),
              ),
              const SizedBox(height: 8),
              Wrap(spacing: 8, runSpacing: 8, children: [
                for (final other in offer.alternatives)
                  FilledButton.tonal(
                    key: Key('account-offer-move $other'),
                    onPressed: () => unawaited(store.takeAccountOffer(session, other)),
                    child: Text('Move to $other'),
                  ),
                TextButton(
                  key: const Key('account-offer-dismiss'),
                  onPressed: () => store.dismissAccountOffer(session),
                  child: const Text('Not now'),
                ),
              ]),
            ]),
          ),
        ),
      ),
    );
  }
}

/// The oldest question [session]'s agent is waiting on, as a form.
class SessionQuestionCard extends StatelessWidget {
  const SessionQuestionCard({super.key, required this.store, required this.session});

  final SessionStore store;
  final ChatSession session;

  @override
  Widget build(BuildContext context) => QuestionCard(
    request: session.pendingQuestions.first.request,
    agent: session.agent,
    more: session.pendingQuestions.length - 1,
    host: appName,
    onAnswer: (answer) => store.answerQuestion(session, answer),
  );
}

/// The oldest secret prompt the host has for [session]: a form whose secret fields are sealed to the host's key, or values it
/// shows. What is typed or shown stays in the card and the answer goes to the host's connection, never into the conversation.
class SessionSecretCard extends StatelessWidget {
  const SessionSecretCard({super.key, required this.store, required this.session});

  final SessionStore store;
  final ChatSession session;

  @override
  Widget build(BuildContext context) {
    final prompt = session.pendingSecrets.first;
    final more = session.pendingSecrets.length - 1;
    final environment = store.secretEnvironment(prompt);
    return switch (prompt) {
      SecretRequestPrompt() => SecretRequestCard(
        key: ValueKey('secret-${prompt.request.context.sessionId}-${prompt.request.context.requestId}'),
        request: prompt.request,
        environment: environment,
        agent: session.agent,
        more: more,
        words: secretWords(AppText.of(context)),
        onReply: (reply) => store.answerSecret(session, prompt, reply),
      ),
      SecretShowPrompt() => SecretShowCard(
        key: ValueKey('secret-${prompt.open.context.sessionId}-${prompt.open.context.requestId}'),
        open: prompt.open,
        environment: environment,
        deliver: prompt.deliver,
        agent: session.agent,
        more: more,
        words: secretWords(AppText.of(context)),
        onReady: (reply) => store.readySecretShow(session, prompt, reply),
        onDone: (shown) => store.finishSecretShow(session, prompt, shown),
      ),
    };
  }
}

/// The messages [session] holds for when its turn ends.
class SessionQueuePanel extends StatelessWidget {
  const SessionQueuePanel({super.key, required this.store, required this.session, required this.toComposer});

  final SessionStore store;
  final ChatSession session;

  /// Puts the text of a message taken out of the queue in the composer, after what is written there.
  final void Function(String text) toComposer;

  void _say(BuildContext context, String? problem) {
    if (problem != null) ShellNotices.maybeOf(context)?.show(problem, kind: NoticeKind.error);
  }

  /// Runs [action], which sends something, saying why in a snackbar if the agent did not take it.
  void _try(BuildContext context, Future<void> Function() action, String what) {
    final notices = ShellNotices.maybeOf(context);
    unawaited(action().catchError((Object error) {
      notices?.show('$what: ${reasonOf(error)}', kind: NoticeKind.error);
    }));
  }

  @override
  Widget build(BuildContext context) => Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
    for (final message in session.steering)
      Padding(
        key: const Key('steer-on-its-way'),
        padding: const EdgeInsets.fromLTRB(4, 0, 4, 4),
        child: Text(
          context.t('queue.on_its_way', {'text': message.text}),
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: TextStyle(color: context.chatLook.muted, fontSize: 12),
        ),
      ),
    if (session.queue.isNotEmpty) _panel(context),
    if (session.pendingPermissions.isNotEmpty && session.queue.isNotEmpty)
      Padding(
        key: const Key('queue-request-waits'),
        padding: const EdgeInsets.fromLTRB(4, 4, 4, 0),
        child: Text(context.t('queue.request_waits'), style: TextStyle(color: context.chatLook.muted, fontSize: 12)),
      ),
  ]);

  Widget _panel(BuildContext context) => QueuePanel(
    lines: [for (final message in session.queue) QueuedLine(message, message.text, attachments: [for (final item in message.attachments) item.name])],
    held: session.queueHeld,
    working: session.status == SessionStatus.working,
    merged: store.queueDelivery == QueueDelivery.merge,
    onEdit: (index, text) => store.editQueued(session, session.queue[index], text),
    onRemove: (index) => store.removeQueued(session, session.queue[index]),
    onClear: () => store.removeQueued(session),
    onSendNext: () => _try(context, () => store.sendQueued(session), 'Not sent'),
    onMergeSend: () => _try(context, () => store.sendMerged(session), 'Not sent'),
    onMergeAll: () => _say(context, store.mergeAllQueued(session)),
    onSteer: (index) => _try(context, () => store.steerQueued(session, session.queue[index]), 'Could not steer'),
    onMerge: (index) => _say(context, store.mergeQueued(session, session.queue[index])),
    onToComposer: (index) => _say(context, store.takeQueued(session, session.queue[index], into: toComposer)),
    onMove: (index, by) => store.moveQueued(session, session.queue[index], by),
    dialog: (context, builder) => showSelectableDialog<String>(context: context, builder: builder),
  );
}

/// What [session]'s tools changed, as the agent reported it.
List<FileChange> sessionChanges(ChatSession session) => changesOf(session.entries);

/// The changes of [session], by file, with the person's marks of viewed kept in the session.
class SessionChangesPane extends StatelessWidget {
  const SessionChangesPane({super.key, required this.store, required this.session, required this.onComment, this.onClose});

  final SessionStore store;
  final ChatSession session;

  /// Adds text to the message being written.
  final ValueChanged<String> onComment;
  final VoidCallback? onClose;

  @override
  Widget build(BuildContext context) => ChangesPane(
    files: sessionChanges(session),
    isViewed: (file) => session.viewedChanges[file.path] == file.version,
    onViewed: (file, on) => store.markViewed(session, file.path, on ? file.version : null),
    onComment: onComment,
    onClose: onClose,
    color: context.shellLook.rail,
    dialog: (context, builder) => showSelectableDialog<String>(context: context, builder: builder),
  );
}

/// What an agent says it has from before, for a person to pick one. Titles are the agent's, and the list asks for more only when told.
class EarlierConversations extends StatefulWidget {
  const EarlierConversations({super.key, required this.list});

  final Future<AcpSessionPage> Function(String? cursor) list;

  @override
  State<EarlierConversations> createState() => _EarlierConversationsState();
}

class _EarlierConversationsState extends State<EarlierConversations> {
  final List<AcpSessionInfo> _found = [];
  String? _cursor;
  bool _loading = true;
  String? _problem;

  @override
  void initState() {
    super.initState();
    unawaited(_more());
  }

  Future<void> _more() async {
    setState(() {
      _loading = true;
      _problem = null;
    });
    try {
      final page = await widget.list(_cursor);
      if (!mounted) return;
      setState(() {
        _found.addAll(page.sessions);
        _cursor = page.nextCursor;
        _loading = false;
      });
    } catch (_) {
      if (!mounted) return;
      setState(() {
        _problem = 'This connection does not offer that.';
        _loading = false;
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: const Text('Earlier conversations'),
      content: SizedBox(
        width: 520,
        height: 420,
        child: Column(children: [
          if (_problem != null)
            Padding(padding: const EdgeInsets.all(8), child: Text(_problem!))
          else if (!_loading && _found.isEmpty)
            const Padding(padding: EdgeInsets.all(8), child: Text('The agent has none here.')),
          Expanded(
            child: ListView.builder(
              itemCount: _found.length,
              itemBuilder: (context, index) {
                final earlier = _found[index];
                final about = [shortLine(earlier.updatedAt), shortLine(earlier.cwd)].whereType<String>().join(' · ');
                return ListTile(
                  title: Text(shortLine(earlier.title) ?? 'Untitled', maxLines: 2, overflow: TextOverflow.ellipsis),
                  subtitle: about.isEmpty ? null : Text(about, maxLines: 1, overflow: TextOverflow.ellipsis),
                  onTap: () => Navigator.of(context).pop(earlier),
                );
              },
            ),
          ),
          if (_loading) const Padding(padding: EdgeInsets.all(8), child: CircularProgressIndicator()),
          if (!_loading && _cursor != null)
            TextButton(onPressed: () => unawaited(_more()), child: const Text('More')),
        ]),
      ),
      actions: [TextButton(onPressed: () => Navigator.of(context).pop(), child: const Text('Close'))],
    );
  }
}
