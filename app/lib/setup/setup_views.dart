import 'dart:async';

import 'package:caney/shell.dart' show NoticeView, ShellNotices;
import 'package:material_ui/material_ui.dart';

import '../forms/schema_fields.dart';
import '../l10n/app_text.dart';
import '../settings/local_file.dart';
import 'setup_controller.dart';

/// What the app does for a need that has a flow of its own: the unlock dialog of the secrets layer, the accounts' sign-in dialog.
typedef SetupOpen = Future<void> Function(SetupNeed need);

/// One need, drawn from what the host says of it: its title and words, what it keeps stopped, and the field its kind asks for (a
/// secret as a password field, a setting by its schema and form, an unlock and a sign-in by the dialogs the app has). Nothing here
/// knows the extension that stated it.
class SetupNeedCard extends StatefulWidget {
  const SetupNeedCard({super.key, required this.need, required this.controller, this.onUnlock, this.onSignIn, this.onRoute});

  final SetupNeed need;
  final SetupController controller;

  /// [onRoute] opens the settings of the route a need names, which is not an account's sign-in.
  final SetupOpen? onUnlock, onSignIn, onRoute;

  @override
  State<SetupNeedCard> createState() => _SetupNeedCardState();
}

class _SetupNeedCardState extends State<SetupNeedCard> {
  final _text = TextEditingController();
  Map<String, Object?> _values = {};
  String? _problem;
  bool _working = false;

  /// The file the person picked for a need that takes one, held until the host has it.
  PickedFile? _file;

  SetupNeed get _need => widget.need;
  Map<String, Object?>? get _table => _need.kind == 'setting' && _need.schema?['type'] == 'object' ? _need.schema : null;

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    final Map<String, Object?> values;
    final table = _table;
    if (table != null) {
      final form = _need.form ?? const {};
      final why = schemaProblem(table, form, _values);
      if (why != null) {
        setState(() => _problem = why);
        return;
      }
      values = collectSchemaValues(table, form, _values);
    } else if (_file case final file? when _text.text.trim().isEmpty) {
      values = {'file': fileValue(file)};
    } else {
      final text = _text.text;
      if (text.trim().isEmpty) {
        setState(() => _problem = context.t(_need.takesFile ? 'setup.file_or_value' : 'setup.empty'));
        return;
      }
      values = {'value': text};
    }
    setState(() {
      _working = true;
      _problem = null;
    });
    final ok = await widget.controller.submit(_need, values);
    // What was typed does not stay in the field once the host has it.
    if (ok) {
      _text.clear();
      _file = null;
    }
    if (!mounted) return;
    setState(() {
      _working = false;
      _problem = ok ? null : widget.controller.problem;
    });
  }

  Future<void> _pick() async {
    final file = await localFilePicker(context);
    if (file != null && mounted) setState(() => _file = file);
  }

  Future<void> _open(SetupOpen open) async {
    await open(_need);
    await widget.controller.refresh();
  }

  Future<void> _skip() async {
    final ok = await widget.controller.skip(_need);
    if (mounted && !ok) setState(() => _problem = widget.controller.problem);
  }

  Widget _field() {
    final need = _need;
    final scheme = Theme.of(context).colorScheme;
    if (need.state == NeedState.met) {
      return Row(children: [
        Icon(Icons.check_circle_outline, size: 18, color: scheme.primary),
        const SizedBox(width: 8),
        Text(context.t('setup.met'), key: Key('setup-met-${need.id}')),
      ]);
    }
    switch (need.kind) {
      case 'sign_in':
        final open = widget.onSignIn;
        return open == null
            ? Text(context.t('setup.sign_in_elsewhere', {'account': need.target}), key: Key('setup-sign-in-note-${need.id}'))
            : Align(
                alignment: Alignment.centerLeft,
                child: FilledButton(key: Key('setup-sign-in-${need.id}'), onPressed: () => unawaited(_open(open)), child: Text(context.t('setup.sign_in'))),
              );
      case 'route':
        final open = widget.onRoute;
        return open == null
            ? Text(context.t('setup.route_elsewhere', {'route': need.target}), key: Key('setup-route-note-${need.id}'))
            : Align(
                alignment: Alignment.centerLeft,
                child: FilledButton(key: Key('setup-route-${need.id}'), onPressed: () => unawaited(_open(open)), child: Text(context.t('setup.route'))),
              );
      case 'unlock' when widget.onUnlock != null:
        return Align(
          alignment: Alignment.centerLeft,
          child: FilledButton(key: Key('setup-unlock-${need.id}'), onPressed: () => unawaited(_open(widget.onUnlock!)), child: Text(context.t('setup.unlock'))),
        );
    }
    final table = _table;
    final secret = need.kind == 'secret' || need.kind == 'unlock';
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      if (table != null)
        SchemaFields(
          schema: table,
          form: need.form ?? const {},
          values: _values,
          onValues: (values) => _values = values,
          idPrefix: 'setup-${need.id}',
          onSubmitted: () => unawaited(_save()),
        )
      else ...[
        if (need.takesFile)
          Padding(
            padding: const EdgeInsets.only(bottom: 8),
            child: Row(children: [
              OutlinedButton(
                key: Key('setup-pick-${need.id}'),
                onPressed: _working || widget.controller.busy ? null : () => unawaited(_pick()),
                child: Text(context.t('setup.pick_file')),
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Text(
                  _file == null ? context.t('setup.no_file') : context.t('setup.file_chosen', {'name': _file!.name, 'size': fileSize(_file!.bytes.length)}),
                  key: Key('setup-file-${need.id}'),
                  overflow: TextOverflow.ellipsis,
                ),
              ),
            ]),
          ),
        TextField(
          key: Key('setup-field-${need.id}'),
          controller: _text,
          obscureText: secret,
          enableSuggestions: !secret,
          autocorrect: !secret,
          enableIMEPersonalizedLearning: !secret,
          autofillHints: null,
          decoration: InputDecoration(hintText: context.t(secret ? 'setup.field.secret' : 'setup.field.value'), border: const OutlineInputBorder()),
          onSubmitted: (_) => unawaited(_save()),
        ),
      ],
      const SizedBox(height: 8),
      Align(
        alignment: Alignment.centerLeft,
        child: FilledButton(
          key: Key('setup-save-${need.id}'),
          onPressed: _working || widget.controller.busy ? null : () => unawaited(_save()),
          child: Text(context.t(need.kind == 'unlock' ? 'setup.unlock' : 'setup.save')),
        ),
      ),
    ]);
  }

  @override
  Widget build(BuildContext context) {
    final need = _need;
    final text = Theme.of(context).textTheme;
    final scheme = Theme.of(context).colorScheme;
    return Card(
      key: Key('setup-need-${need.id}'),
      margin: const EdgeInsets.symmetric(vertical: 6),
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          Row(children: [
            Expanded(child: Text(need.title, style: text.titleMedium)),
            if (need.required && need.state != NeedState.met) Chip(label: Text(context.t('setup.required')), visualDensity: VisualDensity.compact),
          ]),
          if (need.detail case final detail?) Padding(padding: const EdgeInsets.only(top: 4), child: Text(detail, style: text.bodyMedium)),
          for (final what in need.blocks)
            Padding(
              padding: const EdgeInsets.only(top: 4),
              child: Text(context.t('setup.keeps', {'what': what}), key: Key('setup-keeps-${need.id}'), style: text.bodySmall),
            ),
          if (need.state == NeedState.skipped)
            Padding(padding: const EdgeInsets.only(top: 4), child: Text(context.t('setup.left'), key: Key('setup-left-${need.id}'), style: text.bodySmall)),
          const SizedBox(height: 12),
          _field(),
          if (_problem case final problem?)
            Padding(
              padding: const EdgeInsets.only(top: 8),
              child: SelectableText(problem, key: Key('setup-problem-${need.id}'), style: TextStyle(color: scheme.error)),
            ),
          if (!need.required && need.state == NeedState.unmet)
            Align(
              alignment: Alignment.centerRight,
              child: TextButton(key: Key('setup-skip-${need.id}'), onPressed: () => unawaited(_skip()), child: Text(context.t('setup.skip'))),
            ),
        ]),
      ),
    );
  }
}

/// The first start: one page for each owner of a need (Canoa itself, then each extension), each need drawn by [SetupNeedCard]. A
/// person who would rather do it later leaves it, and what waits stays stopped with the reason.
class FirstStartScreen extends StatefulWidget {
  const FirstStartScreen({super.key, required this.controller, required this.onLater, this.onUnlock, this.onSignIn, this.onRoute});

  final SetupController controller;
  final VoidCallback onLater;
  final SetupOpen? onUnlock, onSignIn, onRoute;

  @override
  State<FirstStartScreen> createState() => _FirstStartScreenState();
}

class _FirstStartScreenState extends State<FirstStartScreen> {
  /// The owners the screen has shown, in order: a page does not leave when its needs are met, and a new owner joins at the end.
  final _owners = <String>[];
  int _at = 0;

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: widget.controller,
      builder: (context, _) {
        final state = widget.controller.state;
        for (final owner in state.owners) {
          if (!_owners.contains(owner)) _owners.add(owner);
        }
        if (_owners.isEmpty) return const SizedBox.shrink();
        final at = _at.clamp(0, _owners.length - 1);
        final owner = _owners[at];
        final needs = [for (final need in state.needs) if (need.owner == owner) need];
        final title = needs.isEmpty ? owner : needs.first.ownerTitle;
        final pageDone = needs.every((need) => need.state != NeedState.unmet);
        final last = at == _owners.length - 1;
        final text = Theme.of(context).textTheme;
        return Scaffold(
          key: const Key('first-start'),
          body: SafeArea(
            child: Center(
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 640),
                child: Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 24),
                  child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                    Text(context.t('setup.first.title'), style: text.headlineSmall),
                    const SizedBox(height: 4),
                    Text(context.t('setup.first.intro'), style: text.bodyMedium),
                    const SizedBox(height: 16),
                    LinearProgressIndicator(key: const Key('first-start-progress'), value: (at + 1) / _owners.length),
                    const SizedBox(height: 8),
                    Text(
                      context.t('setup.first.step', {'n': '${at + 1}', 'total': '${_owners.length}', 'owner': title}),
                      key: const Key('first-start-step'),
                      style: text.titleSmall,
                    ),
                    const SizedBox(height: 8),
                    Expanded(
                      child: ListView(children: [
                        for (final need in needs)
                          SetupNeedCard(
                            key: ValueKey('first-start-${need.id}'),
                            need: need,
                            controller: widget.controller,
                            onUnlock: widget.onUnlock,
                            onSignIn: widget.onSignIn,
                            onRoute: widget.onRoute,
                          ),
                      ]),
                    ),
                    Row(children: [
                      TextButton(key: const Key('setup-later'), onPressed: widget.onLater, child: Text(context.t('setup.later'))),
                      const Spacer(),
                      if (at > 0) OutlinedButton(key: const Key('first-start-back'), onPressed: () => setState(() => _at = at - 1), child: Text(context.t('setup.back'))),
                      const SizedBox(width: 8),
                      FilledButton(
                        key: Key(last ? 'first-start-finish' : 'first-start-next'),
                        onPressed: !pageDone ? null : (last ? widget.onLater : () => setState(() => _at = at + 1)),
                        child: Text(context.t(last ? 'setup.finish' : 'setup.next')),
                      ),
                    ]),
                  ]),
                ),
              ),
            ),
          ),
        );
      },
    );
  }
}

/// The page of what is not set up yet: every need still waiting, what each keeps stopped, and what the host has stopped and why.
class SetupNeededPage extends StatelessWidget {
  const SetupNeededPage({super.key, required this.controller, this.onUnlock, this.onSignIn, this.onRoute});

  final SetupController controller;
  final SetupOpen? onUnlock, onSignIn, onRoute;

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      key: const Key('setup-needed-page'),
      appBar: AppBar(title: Text(context.t('setup.page.title'))),
      body: ListenableBuilder(
        listenable: controller,
        builder: (context, _) {
          final state = controller.state;
          final waiting = [for (final need in state.needs) if (need.state != NeedState.met) need];
          final text = Theme.of(context).textTheme;
          return Align(
            alignment: Alignment.topCenter,
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 640),
              child: ListView(padding: const EdgeInsets.all(16), children: [
                if (waiting.isEmpty) Text(context.t('setup.page.none'), key: const Key('setup-none')),
                for (final need in waiting)
                  SetupNeedCard(key: ValueKey('page-${need.id}'), need: need, controller: controller, onUnlock: onUnlock, onSignIn: onSignIn, onRoute: onRoute),
                if (state.blocked.isNotEmpty) ...[
                  const SizedBox(height: 16),
                  Text(context.t('setup.page.stopped'), style: text.titleSmall),
                  for (final blocked in state.blocked)
                    Padding(
                      padding: const EdgeInsets.only(top: 4),
                      child: SelectableText('${blocked.what}: ${blocked.why}', key: Key('setup-stopped-${blocked.what}'), style: text.bodySmall),
                    ),
                ],
              ]),
            ),
          );
        },
      ),
    );
  }
}

/// Opens the Setup needed page over [context]'s navigator.
Future<void> showSetupPage(BuildContext context, SetupController controller, {SetupOpen? onUnlock, SetupOpen? onSignIn, SetupOpen? onRoute}) {
  return Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => SetupNeededPage(controller: controller, onUnlock: onUnlock, onSignIn: onSignIn, onRoute: onRoute)));
}

/// What the home page says when something needs setting up after the first start, with the way to the Setup needed page.
class SetupBanner extends StatelessWidget {
  const SetupBanner({super.key, required this.count, required this.onReview});

  final int count;
  final VoidCallback onReview;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return Material(
      color: scheme.secondaryContainer,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 6),
        child: Row(children: [
          Icon(Icons.tune, size: 18, color: scheme.onSecondaryContainer),
          const SizedBox(width: 8),
          Expanded(
            child: Text(
              context.t('setup.banner', {'count': '$count'}),
              key: const Key('setup-banner'),
              style: TextStyle(color: scheme.onSecondaryContainer),
            ),
          ),
          TextButton(key: const Key('setup-review'), onPressed: onReview, child: Text(context.t('setup.review'))),
        ]),
      ),
    );
  }
}

/// Puts the first-start screen in front of [child] while the host says it is a first start and the person has not put it off, and a
/// banner above it while something needs setting up.
class SetupGate extends StatefulWidget {
  const SetupGate({super.key, required this.controller, required this.child, this.onUnlock, this.onSignIn, this.onRoute});

  final SetupController? controller;
  final Widget child;
  final SetupOpen? onUnlock, onSignIn, onRoute;

  @override
  State<SetupGate> createState() => _SetupGateState();
}

class _SetupGateState extends State<SetupGate> {
  bool _later = false;
  SetupController? _watching;

  /// The host's state is read while the gate stands: at once, and again every few seconds.
  void _watch() {
    final controller = widget.controller;
    if (identical(controller, _watching)) return;
    _watching?.stop();
    _watching = controller;
    controller?.watch();
  }

  @override
  void initState() {
    super.initState();
    _watch();
  }

  @override
  void didUpdateWidget(SetupGate old) {
    super.didUpdateWidget(old);
    _watch();
  }

  @override
  void dispose() {
    _watching?.stop();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final controller = widget.controller;
    if (controller == null) return widget.child;
    return ListenableBuilder(
      listenable: controller,
      builder: (context, _) {
        final state = controller.state;
        if (state.phase == SetupPhase.firstStart && !_later) {
          final screen = FirstStartScreen(controller: controller, onLater: () => setState(() => _later = true), onUnlock: widget.onUnlock, onSignIn: widget.onSignIn, onRoute: widget.onRoute);
          // In the frame's place, this screen shows the window's notices until the frame does.
          final notices = ShellNotices.maybeOf(context);
          if (notices == null) return screen;
          return Stack(children: [
            Positioned.fill(child: screen),
            Positioned(left: 0, right: 0, bottom: 0, child: NoticeView(notices: notices)),
          ]);
        }
        final waiting = state.unmet.length;
        if (state.phase == SetupPhase.ready || waiting == 0) return widget.child;
        return Column(children: [
          SetupBanner(
            count: waiting,
            onReview: () => unawaited(showSetupPage(context, controller, onUnlock: widget.onUnlock, onSignIn: widget.onSignIn, onRoute: widget.onRoute)),
          ),
          Expanded(child: widget.child),
        ]);
      },
    );
  }
}
