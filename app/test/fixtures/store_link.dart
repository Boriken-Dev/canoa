// A host's control channel as far as the program Store goes, scripted: the answers to store/list, report, latest, plan, rollback
// and remove, and an apply that can say things, ask the person and wait to be cancelled. The program names in it are made up.
import 'dart:async';
import 'dart:convert';

import 'package:canoa/acp/link_secret.dart' show LinkSecretIdentity, linkSecretIdentity;
import 'package:canoa/desktop/control_client.dart';
import 'package:canoa/desktop/host_tool.dart';
import 'package:canoa/store/programs.dart';
import 'package:canoa/store/store_jobs.dart';
import 'package:coqui_acp/secret.dart';

import 'fake_accounts.dart' show linkEnds, linkSecret;

int _revisions = 0;

/// A job of the fake host: what `store/jobs` lists.
final class FakeJob {
  FakeJob(this.id, this.provider, this.title, this.action, this.version);

  final String id, provider, title, action;
  final String? version;

  /// `queued`, `running`, `done`, `failed` or `cancelled`.
  String state = 'queued';
  String? waitingFor;
  String? progressText;
  double? fraction;
  final lines = <String>[];
  Map<String, Object?>? result;
  String? error;
  final int created = DateTime.now().microsecondsSinceEpoch;
  int? ended;

  /// Completes when `store/job_cancel` stops the job.
  final cancelRequested = Completer<void>();

  /// What it waits at, and where the answer goes.
  Map<String, Object?>? question;
  Completer<Map<String, Object?>>? answering;

  /// Opens a sealed answer with the key the question was made with.
  Future<Map<String, Object?>> Function(Object? sealed)? opening;

  /// The link that follows it and the request's id there, when it was started by `store/apply`.
  void Function(Map<String, Object?> message)? follower;
  int? followedAs;

  Map<String, Object?> get row => {
    'id': id,
    'revision': ++_revisions,
    'provider': provider,
    'program': provider.replaceAll('_store', ''),
    'title': title,
    'action': action,
    'version': version,
    'state': state,
    'waiting_for': ?waitingFor,
    'progress': progressText == null ? null : {'text': progressText, 'fraction': ?fraction},
    'lines': List.of(lines),
    'result': result,
    'question': question,
    'error': error == null ? null : {'code': -32002, 'message': error},
    'created': created,
    'ended': ended,
  };
}

/// What an apply in progress can do: tell the person, ask them, and notice the job being cancelled. It runs as a job of the host:
/// the link that started it closing stops nothing.
final class FakeApply {
  FakeApply._(this._link, this.id, this.params, this.job, this._host);

  final _FakeLink? _link;
  final FakeStoreHost _host;
  final int id;
  final Map<String, Object?> params;
  final FakeJob job;

  /// Completes when the job is cancelled (`store/job_cancel`), which is how the real host stops an install.
  Future<void> get cancelled => job.cancelRequested.future;

  void say(String text) {
    job.lines.add(text);
    _link?._notify({'id': id, 'job': job.id, 'text': text});
    _host._changed(job);
  }

  void progress(String text, double fraction) {
    job.progressText = text;
    job.fraction = fraction;
    _link?._notify({'id': id, 'job': job.id, 'text': text, 'fraction': fraction});
    _host._changed(job);
  }

  /// Puts a question to the person the way the real host does: the job waits with the question and the key made for it in its row,
  /// and the answer comes sealed to that key through `store/job_answer`. Gives what the host reads once it opens the answer
  /// (`{values, secrets}`), or `{cancelled: true}` when the job was cancelled while it waited.
  Future<Map<String, Object?>> ask(String title, Map<String, Object?> schema) async {
    final ends = await linkEnds();
    final now = DateTime.now().millisecondsSinceEpoch ~/ 1000;
    final context = AcpSecretContext(sessionId: 'store:${job.provider}', requestId: 'canoa-secret-${job.id}', message: title, schema: jsonEncode(schema));
    final receiver = await AcpSecretReceiver.create(AcpSecretMethod.request, context, ends.host, ends.app.identity.prover.id, now);
    final properties = schema['properties'] is Map ? (schema['properties'] as Map).cast<String, Object?>() : const <String, Object?>{};
    final answered = Completer<Map<String, Object?>>();
    job.state = 'waiting';
    job.question = {
      'title': title,
      'schema': schema,
      'sealing': AcpSecretRequestParams(context: context, recipient: receiver.recipient).toJson(),
    };
    job.answering = answered;
    job.opening = (sealed) async {
      final reply = AcpSecretRequestReply.fromJson(sealed, (name) => properties[name] is Map && (properties[name] as Map)['writeOnly'] == true);
      if (reply is! AcpSecretAccepted) return {'cancelled': true};
      final opened = await receiver.openValues(ends.hostVerifier, ends.app.identity.prover.id, reply.plain, reply.sealed, reply.auth, now);
      return {
        'values': opened.plain,
        'secrets': {for (final MapEntry(:key, :value) in opened.secrets.entries) key: value.text},
      };
    };
    _host._changed(job);
    final given = await answered.future;
    job.state = 'running';
    job.question = null;
    job.answering = null;
    job.opening = null;
    _host._changed(job);
    return given;
  }
}

/// One store of the fake host.
final class FakeStore {
  FakeStore(
    this.provider, {
    required this.title,
    this.serves = const [],
    this.copies = const [],
    this.latest,
    this.plan,
    this.latestFails,
    this.latestNote,
    this.runtime = false,
    this.extensionType,
    this.library,
    this.libraryTitle,
    this.summary,
    this.icon,
    this.commands = const [],
    this.endpoints = const [],
    this.homepage,
  });

  /// What `store/list` says of the program besides its name, when the store says it.
  final String? summary, icon, homepage;
  final List<String> commands, endpoints;

  /// The id of the type a library adds that the store belongs to, which `store/list` gives with the programs.
  final String? extensionType;

  /// The library that offers the store, which `store/list` gives with the programs.
  final String? library;

  /// The library's own name for itself, which `store/list` gives beside its id for a type's program.
  final String? libraryTitle;

  final String provider, title;

  /// Whether the store is a program no type claims (a runtime), which `store/list` gives only when asked for `programs`.
  final bool runtime;
  List<Map<String, Object?>> serves;
  List<Map<String, Object?>> copies;

  /// The version the publisher says is newest; null answers that it is not known.
  String? latest;
  String? latestFails;

  /// While set and not completed, the publisher does not answer: `store/latest` for this store waits for it.
  Completer<void>? latestHolds;

  /// A caveat the host sends beside the newest version.
  String? latestNote;

  /// The plan `store/plan` answers with, by action; the token is added.
  Map<String, Map<String, Object?>>? plan;
}

Map<String, Object?> _noModels(Map<String, Object?> given) => {'type': given['type'], 'models': <Object?>[]};

/// The host's end: stores, a record of every request, and handlers a test replaces.
final class FakeStoreHost {
  FakeStoreHost(this.stores);

  final List<FakeStore> stores;

  /// The types `store/extensions` answers with.
  List<Map<String, Object?>> extensionTypes = const [];

  /// The host's `[host]` table as `config/get`, `config/check` and `config/set` have it; null when canoa.cfg has none.
  Map<String, Object?>? hostTable;

  /// The source `assistant/info` says the host's assistant is set to; null is a host with no `[host.assistant]`, which answers
  /// `assistant/info` as not configured and refuses `assistant/open`. The preset and the session `assistant/open` names.
  String? assistantSource;
  String assistantPreset = 'assistant', assistantSession = 'assistant-1';

  /// The grants `host/grants` says this key holds.
  List<String> grants = ['store.read', 'store.programs'];

  /// What `config/check` refuses with, in the host's words; null accepts.
  String? checkRefusal;

  /// What `extension/catalogs` answers: the extensions catalogs and their entries, as the host's index words them.
  Object? catalogIndex;

  /// What `extension/plan` refuses with, in the host's words; null makes a plan of the entry.
  String? extensionPlanRefusal;

  /// What `extension/apply` refuses with; null installs, which writes `[host.extensions.NAME]` as the host does.
  String? extensionApplyRefusal;

  /// What `extension/apply` and `extension/remove` answer for `restart`: true as a host that reads its extensions when it starts, false as
  /// one that serves a new extension at once.
  bool extensionRestart = true;

  /// What `shell/list` answers: the shells found, the host's choice and what each agent entry is told.
  Map<String, Object?> shellReport = {'shells': <Object?>[], 'agents': <Object?>[]};

  /// What `store/models` answers for a Store type's models, as the host words it (the library's rows and the type's settings).
  Map<String, Object?> Function(Map<String, Object?> given) modelsAnswer = _noModels;

  /// What `store/source_check` answers, given its params; null is a host that has no such method. While [sourceGate] is set and
  /// not completed, it does not answer.
  Map<String, Object?> Function(Map<String, Object?> given)? sourceAnswer;
  Completer<void>? sourceGate;

  /// What `store/model` does to the host's models, given its params; what `store/model_setting` answers, given its params.
  void Function(Map<String, Object?> given)? onModel;
  Map<String, Object?> Function(Map<String, Object?> given)? onSetting;

  /// Every line the app sent on any link, whole, to look for what must never be in one.
  final wire = <String>[];

  /// Every request as `method provider`, in the order they came.
  final calls = <String>[];

  /// The params of each request, by method, in the order they came.
  final params = <String, List<Map<String, Object?>>>{};

  /// When set, a plan (`store/plan`, `extension/plan`) is answered only once this completes, as a host that has to ask the publisher does.
  Completer<void>? planGate;

  /// How many links were opened.
  int links = 0;

  /// Links closed by the caller.
  int closedLinks = 0;

  /// Answers [method] with an error instead, by the provider it names (or any).
  final failures = <String, ControlFailed>{};

  /// The jobs the host keeps, in the order they were made.
  final jobs = <FakeJob>[];
  final _watchers = <_FakeLink>[];
  int _jobCount = 0;
  Future<void>? _turn;
  bool namesWaitingJobs = false;

  /// `store/job_answer`: the host refuses a secret sent as text, and opens a sealed answer with the question's key.
  Future<Object?> _jobAnswer(Map<String, Object?> given) async {
    calls.add('store/job_answer');
    params.putIfAbsent('store/job_answer', () => []).add(given);
    final job = jobs.where((each) => each.id == given['id']).firstOrNull;
    if (job == null) throw ControlFailed(-32003, 'there is no job ${given['id']}');
    final waiting = job.answering;
    if (waiting == null || waiting.isCompleted) throw ControlFailed(-32002, '${job.id} asks nothing now');
    final answer = (given['answer'] as Map).cast<String, Object?>();
    if (answer.containsKey('secrets')) throw const ControlFailed(-32602, 'a secret is not sent as text: seal it to the key of the question and send `sealed`');
    if (answer['sealed'] == null || job.opening == null) throw const ControlFailed(-32602, 'this question is sealed: answer with `sealed` alone');
    waiting.complete(await job.opening!(answer['sealed']));
    return {'job': job.row};
  }

  /// Ends the links that watch the jobs, as a host that restarts does: whoever watched reads again when it can.
  Future<void> dropWatchers() async {
    for (final watcher in List.of(_watchers)) {
      await watcher.close();
    }
  }

  /// How many links watch the jobs now.
  int get watching => _watchers.length;

  void _changed(FakeJob job) {
    job.follower?.call({'jsonrpc': '2.0', 'method': 'store/job', 'params': {'id': job.followedAs, 'job': job.row}});
    for (final watcher in List.of(_watchers)) {
      watcher._emit({'jsonrpc': '2.0', 'method': 'store/job', 'params': {'job': job.row}});
    }
  }

  FakeJob _makeJob(String provider, Map<String, Object?> plan) {
    final job = FakeJob('job-${++_jobCount}', provider, store(provider).title, '${plan['action'] ?? 'install'}', plan['version'] as String?);
    if (namesWaitingJobs) job.waitingFor = jobs.where((each) => each.ended == null).lastOrNull?.title;
    jobs.add(job);
    _changed(job);
    return job;
  }

  /// Carries the job out after the ones ahead of it, one at a time, as the host does; its answer is the one `store/apply` gives.
  Future<Object?> _run(FakeJob job, FakeStore store, Map<String, Object?> plan, FakeApply apply) async {
    final before = _turn ?? Future<void>.value();
    final ended = Completer<void>();
    _turn = ended.future;
    try {
      await Future.any([before, job.cancelRequested.future]);
      if (job.cancelRequested.isCompleted) throw const ControlFailed(-32002, 'cancelled before it started');
      job.state = 'running';
      _changed(job);
      final result = onApply == null
          ? () async {
              apply.say('Installing ${store.title}');
              return {'applied': true, 'version': plan['version'], 'dir': '/programs/${store.provider}'};
            }()
          : onApply!(apply);
      final done = await result;
      if (job.cancelRequested.isCompleted) throw const ControlFailed(-32002, 'cancelled');
      afterApply?.call(store, plan);
      job.state = 'done';
      job.result = {...(done as Map<String, Object?>), 'job': job.id};
      return job.result;
    } on ControlFailed catch (failure) {
      job.state = job.cancelRequested.isCompleted ? 'cancelled' : 'failed';
      job.error = failure.message;
      rethrow;
    } finally {
      job.ended = DateTime.now().millisecondsSinceEpoch;
      job.progressText = null;
      ended.complete();
      _changed(job);
    }
  }

  /// What `store/apply` does. By default it says one line and succeeds with the plan's version.
  Future<Object?> Function(FakeApply apply)? onApply;

  /// What a successful apply changes in the stores, such as the copy now found.
  void Function(FakeStore store, Map<String, Object?> plan)? afterApply;

  HostLink open() {
    links++;
    return _FakeLink(this);
  }

  /// A client over a link of this host.
  ControlClient client({Duration? timeout}) => timeout == null ? ControlClient(open()) : ControlClient(open(), timeout: timeout);

  /// A [ProgramStores] over this host, as the app makes one: the shared link for questions, a link of its own for each apply.
  /// [timeout] is how long the shared link waits for an answer.
  ProgramStores programs({String? kind, Duration? timeout, bool jobs = false}) {
    final shared = client(timeout: timeout);
    final held = jobs ? (StoreJobs(open: () async => client(), control: () async => shared, retryAfter: const Duration(milliseconds: 50))..start()) : null;
    return ProgramStores(control: () async => shared, open: () async => client(), kind: kind, jobs: held);
  }

  FakeStore store(String provider) => stores.firstWhere((each) => each.provider == provider);

  Map<String, Object?> _list(Map<String, Object?> given) {
    final programs = given['kind'] == 'programs';
    return {
      'stores': [
        for (final each in stores.where(
          (each) => programs ? each.runtime || each.extensionType != null : !each.runtime && each.extensionType == null,
        ))
          {
            if (programs) ...{'library': ?each.library, 'library_title': ?each.libraryTitle, 'type': ?each.extensionType},
            'provider': each.provider,
            'program': each.provider.replaceAll('_store', ''),
            'title': each.title,
            'publisher': 'A Publisher',
            'serves': each.serves,
            'channels': <String>[],
            'summary': ?each.summary,
            'icon': ?each.icon,
            'homepage': ?each.homepage,
            'commands': each.commands,
            'endpoints': each.endpoints,
          },
      ],
    };
  }

  /// What the host kept of each store's newest version, as `store/overview` gives it: the answer with `checked` and `stale`.
  final kept = <String, Map<String, Object?>>{};

  Object? _answer(String method, Map<String, Object?> given) {
    // What the host grants this key is not a store request, so it is not in [calls].
    if (method == 'host/grants') return {'grants': grants};
    if (method == 'assistant/info' || method == 'assistant/open') {
      // Asking whether there is an assistant is not a store request, so only opening it is in [calls].
      if (method == 'assistant/open') calls.add(method);
      params.putIfAbsent(method, () => []).add(given);
      final source = assistantSource;
      if (method == 'assistant/info') return {'configured': source != null, 'source': source, 'preset': source == null ? null : assistantPreset};
      if (source == null) throw const ControlFailed(-32002, 'this host has no assistant: [host.assistant] is not set');
      return {'session_id': assistantSession, 'created': true, 'source': source, 'cwd': '/assistant', 'preset': assistantPreset};
    }
    if (method == 'store/models' || method == 'store/model' || method == 'store/model_setting') {
      calls.add(method);
      params.putIfAbsent(method, () => []).add(given);
      if (failures[method] case final failure?) throw failure;
      if (method == 'store/models') return modelsAnswer(given);
      if (method == 'store/model') {
        onModel?.call(given);
        return {'ok': true, 'model': given['model'], 'action': given['action']};
      }
      return onSetting?.call(given) ?? {'ok': true, 'model': given['model'], 'values': given['values']};
    }
    if (method == 'speech/enable') {
      calls.add(method);
      params.putIfAbsent(method, () => []).add(given);
      if (failures[method] case final failure?) throw failure;
      return {'name': given['offer'], 'provider': 'speech_endpoint', 'model': given['model'], 'saved': true};
    }
    final provider = given['provider'] as String?;
    final key = '$method ${provider ?? ''}'.trim();
    calls.add(key);
    params.putIfAbsent(method, () => []).add(given);
    if (failures[method] ?? failures[key] case final failure?) throw failure;
    if (method == 'store/extensions') return {'types': extensionTypes};
    if (method == 'extension/catalogs') return catalogIndex ?? {'schema': 1, 'sources': <Object?>[], 'entries': <Object?>[]};
    if (method == 'extension/plan') {
      if (extensionPlanRefusal != null) throw ControlFailed(-32002, extensionPlanRefusal!);
      return {
        'action': 'install',
        'version': null,
        'downloads': [
          {'url': 'https://example.org/${given['name']}.lib', 'bytes': null, 'check': {'kind': 'sha256', 'value': 'ab' * 32}},
        ],
        'steps': <Object?>[],
        'changes': [
          {'kind': 'canoa_cfg', 'target': '[host.extensions.${given['name']}]', 'detail': 'Names the library.', 'undone_by_uninstall': true},
        ],
        'notices': ['An extension is code the host loads into its own process: it runs with your access.'],
        'token': 'token-${given['name']}',
        'extension': {'catalog': given['catalog'], 'name': given['name'], 'provider': 'p'},
      };
    }
    if (method == 'extension/apply') {
      if (extensionApplyRefusal != null) throw ControlFailed(-32002, extensionApplyRefusal!);
      final name = ((given['plan'] as Map)['extension'] as Map)['name'] as String;
      hostTable = {
        ...?hostTable,
        'extensions': {
          ...?(hostTable?['extensions'] as Map?)?.cast<String, Object?>(),
          name: {'library': '/home/extensions/$name/$name.lib', 'provider': 'p', 'sha256': 'ab' * 32},
        },
      };
      return {'installed': true, 'name': name, 'path': '/home/extensions/$name/$name.lib', 'restart': extensionRestart, if (!extensionRestart) 'generation': 2};
    }
    if (method == 'extension/remove') {
      final extensions = {...?(hostTable?['extensions'] as Map?)?.cast<String, Object?>()};
      if (extensions.remove(given['name']) == null) throw ControlFailed(-32002, 'there is no extension ${given['name']} in canoa.cfg');
      hostTable = extensions.isEmpty ? null : {...?hostTable, 'extensions': extensions};
      return {'removed': true, 'files_removed': true, 'restart': extensionRestart};
    }

    if (method == 'shell/list') return shellReport;
    if (method == 'config/get') return {'section': given['section'], 'value': hostTable, 'restart': true};
    if (method == 'config/check') {
      if (checkRefusal != null) throw ControlFailed(-32002, checkRefusal!);
      return {'valid': true};
    }
    if (method == 'config/set') {
      hostTable = given['value'] is Map ? {for (final MapEntry(:key, :value) in (given['value'] as Map).entries) '$key': value} : null;
      return {'section': given['section'], 'restart': true};
    }
    if (method == 'store/list') return _list(given);
    if (method == 'store/overview') {
      if (failures['store/overview'] ?? failures['store/list'] case final failure?) throw failure;
      final rows = (_list(given)['stores'] as List).cast<Map<String, Object?>>();
      return {
        'stores': [
          for (final row in rows)
            {
              ...row,
              if (failures['store/report'] ?? failures['store/report ${row['provider']}'] case final failure?)
                'problem': failure.message
              else
                'report': {'copies': stores.firstWhere((each) => each.provider == row['provider']).copies},
              'latest': ?kept[row['provider']],
            },
        ],
      };
    }
    if (method == 'store/source_check' && sourceAnswer != null) return sourceAnswer!(given);
    final store = stores.where((each) => each.provider == provider).firstOrNull;
    if (method == 'store/jobs') return {'jobs': [for (final job in jobs) job.row]};
    if (method == 'store/job_cancel') {
      final job = jobs.where((each) => each.id == given['id']).firstOrNull;
      if (job == null) throw ControlFailed(-32003, 'there is no job ${given['id']}');
      if (!{'queued', 'running', 'waiting'}.contains(job.state)) throw ControlFailed(-32002, '${job.id} has ended already');
      if (!job.cancelRequested.isCompleted) job.cancelRequested.complete();
      if (job.answering case final waiting? when !waiting.isCompleted) waiting.complete({'cancelled': true});
      if (job.state == 'queued') {
        // A job that never started is dropped at once; a running one ends when its install does.
        job.state = 'cancelled';
        job.error = 'cancelled before it started';
        job.ended = DateTime.now().millisecondsSinceEpoch;
        _changed(job);
      }
      return {'job': job.row};
    }
    if (store == null) throw ControlFailed(-32003, 'this host has no store $provider');
    switch (method) {
      case 'store/queue':
        final plan = {for (final MapEntry(:key, :value) in (given['plan'] as Map).entries) '$key': value};
        final job = _makeJob(store.provider, plan);
        final apply = FakeApply._(null, 0, given, job, this);
        unawaited(_run(job, store, plan, apply).then<void>((_) {}, onError: (Object _) {}));
        return {'job': job.row};
      case 'store/report':
        return {'copies': store.copies};
      case 'store/latest':
        if (store.latest == null) return {'known': false, 'unknown_because': store.latestFails ?? 'the publisher did not answer'};
        return kept[store.provider] = {
          'known': true,
          'version': store.latest,
          if (store.latestNote != null) 'note': store.latestNote,
          'checked': DateTime.now().millisecondsSinceEpoch,
          'stale': false,
        };
      case 'store/plan':
        final action = given['action'] as String;
        final made = store.plan?[action] ?? {'action': action, 'version': store.latest, 'downloads': <Object?>[], 'changes': <Object?>[]};
        return {...made, 'action': action, 'token': 'token-${calls.length}'};
      case 'store/rollback':
        return {'provider': provider, 'version': '0.9.0', 'dir': '/programs/x/0.9.0'};
      case 'store/remove':
        return {'provider': provider, 'removed': true};
    }
    throw ControlFailed(-32601, 'this host has no such method');
  }
}

final class _FakeLink implements HostLink, HostLinkBinding {
  _FakeLink(this._host);

  final FakeStoreHost _host;
  final _out = StreamController<String>(sync: false);
  final closed = Completer<void>();
  final _questions = <String, Completer<Object?>>{};

  @override
  Stream<String> get messages => _out.stream;

  @override
  Future<LinkSecretIdentity?> secretBinding() => linkSecretIdentity(linkSecret);

  void _emit(Map<String, Object?> message) {
    if (!_out.isClosed) _out.add(jsonEncode(message));
  }

  void _notify(Map<String, Object?> params) => _emit({'jsonrpc': '2.0', 'method': 'store/progress', 'params': params});

  @override
  Future<void> send(String message) async {
    if (closed.isCompleted) throw StateError('the link has ended');
    _host.wire.add(message);
    final request = jsonDecode(message) as Map<String, Object?>;
    final method = request['method'];
    if (method == null) {
      // An answer to a question the apply asked.
      final waiting = _questions.remove(request['id']);
      if (waiting != null && request['result'] is Map) waiting.complete(request['result']);
      return;
    }
    final id = request['id'];
    final given = {for (final MapEntry(:key, :value) in ((request['params'] as Map?) ?? const {}).entries) '$key': value};
    unawaited(() async {
      try {
        final Object? result;
        if (method == 'store/apply') {
          result = await _apply(id as int, given);
        } else if (method == 'store/job_answer') {
          result = await _host._jobAnswer(given);
        } else if (method == 'store/jobs' && given['watch'] == true) {
          _host.params.putIfAbsent('store/jobs', () => []).add(given);
          if (_host.failures['store/jobs'] case final failure?) throw failure;
          _host._watchers.add(this);
          result = {'jobs': [for (final job in _host.jobs) job.row], 'watching': true};
        } else {
          if (method == 'store/latest') await _host.stores.where((each) => each.provider == given['provider']).firstOrNull?.latestHolds?.future;
          if (method == 'store/source_check') await _host.sourceGate?.future;
          result = _host._answer(method as String, given);
          if (method == 'store/plan' || method == 'extension/plan') await _host.planGate?.future;
        }
        _emit({'jsonrpc': '2.0', 'id': id, 'result': result});
      } on ControlFailed catch (failure) {
        _emit({'jsonrpc': '2.0', 'id': id, 'error': {'code': failure.code, 'message': failure.message}});
      } on Object {
        // The link closed under it.
      }
    }());
  }

  Future<Object?> _apply(int id, Map<String, Object?> given) async {
    final provider = given['provider'] as String?;
    _host.calls.add('store/apply $provider');
    _host.params.putIfAbsent('store/apply', () => []).add(given);
    if (_host.failures['store/apply'] case final failure?) throw failure;
    final store = _host.store(provider!);
    final plan = {for (final MapEntry(:key, :value) in (given['plan'] as Map).entries) '$key': value};
    final job = _host._makeJob(provider, plan);
    job.follower = _emit;
    job.followedAs = id;
    _notifyJob(id, job);
    final apply = FakeApply._(this, id, given, job, _host);
    return _host._run(job, store, plan, apply);
  }

  void _notifyJob(int id, FakeJob job) => _emit({'jsonrpc': '2.0', 'method': 'store/job', 'params': {'id': id, 'job': job.row}});

  @override
  Future<void> close() async {
    if (closed.isCompleted) return;
    _host._watchers.remove(this);
    _host.closedLinks++;
    closed.complete();
    for (final waiting in _questions.values) {
      if (!waiting.isCompleted) waiting.completeError(StateError('closed'));
    }
    await _out.close();
  }
}

/// A report's copy as the host words it.
Map<String, Object?> copyOf(String version, {bool managed = true, String path = '/programs/x/current/x', Object? update}) => {
  'path': path,
  'version': version,
  'manager': managed ? 'CANOA' : 'UNKNOWN',
  'managed': managed,
  'self_updates': false,
  'update': update ?? {'kind': 'by_store'},
};

/// A plan as the host words it, the way an install of [version] would.
Map<String, Object?> planOf(
  String action,
  String version, {
  String? from,
  List<Map<String, Object?>> downloads = const [],
  List<Map<String, Object?>> changes = const [],
  List<String> steps = const [],
  List<String> notices = const [],
  int? bytes,
}) => {
  'action': action,
  'version': version,
  'from_version': from,
  'downloads': downloads,
  'steps': steps,
  'changes': changes,
  'bytes': bytes,
  'notices': notices,
};

/// The harness `claude`-like store of the fake host, serving a provider id.
FakeStore claudeLike({List<Map<String, Object?>> copies = const [], String? latest, Map<String, Map<String, Object?>>? plan}) => FakeStore(
  'one_store',
  title: 'Program One',
  serves: [
    {'provider': 'one', 'when': <String, Object?>{}},
  ],
  copies: copies,
  latest: latest,
  plan: plan,
);

/// A store whose program a stdio source selects by its harness setting.
FakeStore whenLike({List<Map<String, Object?>> copies = const [], String? latest}) => FakeStore(
  'two_store',
  title: 'Program Two',
  serves: [
    {'provider': 'stdio', 'when': {'harness': 'two'}},
  ],
  copies: copies,
  latest: latest,
);

/// Shorthand for tests that read a status.
ProgramStatus? statusOf(ProgramStores programs, String provider) => programs.status(provider);
