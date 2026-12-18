import 'dart:async';

import 'package:flutter/foundation.dart';

import '../desktop/control_client.dart' show ControlFailed;

/// What the app asks the host with: `setup/state`, `setup/submit` and `setup/skip`.
typedef SetupCall = Future<Object?> Function(String method, Map<String, Object?> params);

/// Where the host is in its setup: a first start, something needed later, or nothing.
enum SetupPhase {
  firstStart('first_start'),
  needed('needed'),
  ready('ready');

  const SetupPhase(this.word);

  /// The word the host says.
  final String word;

  static SetupPhase of(Object? word) => values.firstWhere((each) => each.word == word, orElse: () => ready);
}

/// Whether a need is waiting for the person.
enum NeedState { unmet, skipped, met }

/// One thing that must be in place before something starts, as the host describes it: the extension's own words, schema and form,
/// so nothing is drawn by hand for an extension.
final class SetupNeed {
  const SetupNeed({
    required this.id,
    required this.owner,
    required this.ownerTitle,
    required this.title,
    required this.state,
    this.detail,
    this.kind = 'setting',
    this.target = '',
    this.blocks = const [],
    this.required = false,
    this.schema,
    this.form,
  });

  factory SetupNeed.read(Map<Object?, Object?> raw) => SetupNeed(
    id: '${raw['id']}',
    owner: '${raw['owner']}',
    ownerTitle: '${raw['owner_title'] ?? raw['owner']}',
    title: "${raw['title']}",
    detail: raw['detail'] is String ? raw['detail'] as String : null,
    kind: raw['kind'] is String ? raw['kind'] as String : 'setting',
    target: raw['target'] is String ? raw['target'] as String : '',
    blocks: [for (final each in raw['blocks'] as List<Object?>? ?? const []) '$each'],
    required: raw['required'] == true,
    state: switch (raw['state']) {
      'met' => NeedState.met,
      'skipped' => NeedState.skipped,
      _ => NeedState.unmet,
    },
    schema: raw['schema'] is Map ? (raw['schema'] as Map).cast<String, Object?>() : null,
    form: raw['form'] is Map ? (raw['form'] as Map).cast<String, Object?>() : null,
  );

  /// `OWNER.NAME`.
  final String id, owner, ownerTitle, title;
  final String? detail;

  /// `setting`, `secret`, `unlock`, `sign_in` or `route`; a key without the grant is told none of it and reads as a setting.
  final String kind;

  /// The key, secret id, store name, account or network route the host holds.
  final String target;

  /// What stays stopped while it is unmet.
  final List<String> blocks;

  /// Whether what it blocks cannot run without it: a required need cannot be left.
  final bool required;
  final NeedState state;

  /// The value it asks for, as a guatiao schema (JSON); null is one line of text.
  final Map<String, Object?>? schema;
  final Map<String, Object?>? form;

  bool get unmet => state == NeedState.unmet;

  /// Whether the need asks for a file of the person's own device: a secret whose schema is a string of `format` `binary`. The card
  /// then offers a control that picks the file beside the field that takes text.
  bool get takesFile => kind == 'secret' && schema?['type'] == 'string' && schema?['format'] == 'binary';
}

/// Something the host keeps stopped, and why.
final class SetupBlocked {
  const SetupBlocked(this.what, this.why);

  final String what, why;
}

/// The host's answer to `setup/state`.
final class SetupState {
  const SetupState({this.phase = SetupPhase.ready, this.needs = const [], this.blocked = const [], this.revision = ''});

  factory SetupState.read(Object? raw) {
    if (raw is! Map) return const SetupState();
    return SetupState(
      phase: SetupPhase.of(raw['phase']),
      needs: [for (final each in raw['needs'] as List<Object?>? ?? const []) if (each is Map) SetupNeed.read(each)],
      blocked: [
        for (final each in raw['blocked'] as List<Object?>? ?? const [])
          if (each is Map) SetupBlocked('${each['what']}', '${each['why']}'),
      ],
      revision: '${raw['revision'] ?? ''}',
    );
  }

  final SetupPhase phase;
  final List<SetupNeed> needs;
  final List<SetupBlocked> blocked;
  final String revision;

  /// The needs waiting for the person.
  List<SetupNeed> get unmet => [for (final need in needs) if (need.unmet) need];

  /// The owners of [unmet], in the order the host lists them: one page of the first-start screen each.
  List<String> get owners => [
    for (final owner in {for (final need in needs) need.owner})
      if (needs.any((need) => need.owner == owner && need.state != NeedState.met)) owner,
  ];

  /// The needs of [owner] that are not met.
  List<SetupNeed> of(String owner) => [for (final need in needs) if (need.owner == owner && need.state != NeedState.met) need];

  /// Why [what] is stopped, in the host's words, or null.
  String? whyStopped(String what) => blocked.where((each) => each.what == what).firstOrNull?.why;
}

/// The setup the host reports: read when the app starts, on each `setup/changed` the host pushes (a secret put or forgotten, an
/// account signed in, canoa.cfg written, a daemon that stopped) and when the link is made anew. Where the host pushes nothing to this
/// app (a key without the grant to be told) it is read on a slow timer instead. A secret given here goes to the host and is never
/// kept: [submit] hands it over and forgets it.
class SetupController extends ChangeNotifier {
  SetupController(this._call);

  final SetupCall _call;
  SetupState state = const SetupState();

  /// Whether the host has answered at least once.
  bool loaded = false;

  /// Why the last answer was refused, in the host's words, which never hold a value.
  String? problem;
  bool busy = false;
  Timer? _timer;
  bool _disposed = false;
  bool _pushed = false;

  /// Reads the host's state; a host that has no such method (an older one) has nothing to set up.
  Future<void> refresh() async {
    final Object? raw;
    try {
      raw = await _call('setup/state', const {});
    } on ControlFailed catch (error) {
      if (error.code == -32601) _set(const SetupState());
      return;
    } on Object {
      return;
    }
    _set(SetupState.read(raw));
  }

  void _set(SetupState next) {
    if (_disposed) return;
    final changed = !loaded || next.revision != state.revision || next.phase != state.phase || next.needs.length != state.needs.length;
    loaded = true;
    state = next;
    if (changed) notifyListeners();
  }

  /// Reads the state now, and then every [fallback] until the host is known to push (see [pushing]) or the controller is
  /// disposed or stopped.
  void watch([Duration fallback = const Duration(minutes: 1)]) {
    _timer?.cancel();
    _timer = null;
    unawaited(refresh());
    if (!_pushed) _timer = Timer.periodic(fallback, (_) => unawaited(refresh()));
  }

  /// The host pushes `setup/changed` to this app, and has just attached or attached again: nothing is read on a timer from now on,
  /// and the state is read now, which is what a link made anew needs.
  void pushing() {
    _pushed = true;
    _timer?.cancel();
    _timer = null;
    unawaited(refresh());
  }

  /// The host said something moved: reads the state.
  void heard() => unawaited(refresh());

  /// Stops reading the state on a timer; [refresh] still reads it once when asked.
  void stop() {
    _timer?.cancel();
    _timer = null;
  }

  /// Answers [need] with [values] (`{'value': ...}` for one value). True when the host took it; false with [problem] its words.
  Future<bool> submit(SetupNeed need, Map<String, Object?> values) async {
    return _answer('setup/submit', {'need': need.id, 'values': values});
  }

  /// Leaves [need] alone.
  Future<bool> skip(SetupNeed need) => _answer('setup/skip', {'need': need.id});

  Future<bool> _answer(String method, Map<String, Object?> params) async {
    busy = true;
    problem = null;
    notifyListeners();
    try {
      final raw = await _call(method, params);
      if (raw is Map) _set(SetupState.read(raw['state']));
      return true;
    } on ControlFailed catch (error) {
      problem = error.message;
      return false;
    } on Object catch (error) {
      problem = '$error';
      return false;
    } finally {
      busy = false;
      if (!_disposed) notifyListeners();
    }
  }

  @override
  void dispose() {
    _disposed = true;
    _timer?.cancel();
    super.dispose();
  }
}
