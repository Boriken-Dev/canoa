import 'dart:async';

import 'package:coqui_acp/secret.dart';
import 'package:coqui_acp_chat_ui/accounts.dart' show SealedSignInAsk;
import 'package:flutter/foundation.dart';

import '../acp/link_secret.dart';
import '../accounts/accounts_host.dart' show openSealedAsk;
import '../desktop/control_client.dart';
import '../desktop/host_control.dart';
import '../forms/form_types.dart' show SecretSource;

/// One secret the host holds or keeps, as the table shows it: where it is kept, what it is called and how long it has left. Never its value.
final class SecretRow {
  const SecretRow({required this.provider, required this.name, required this.kept, this.session, this.expiresIn, this.foreign = false, this.summary, this.canForget = true, this.copy = false});

  /// The host's provider entry that holds it (`form` for what the person typed, `system` for the operating system's store).
  final String provider;
  final String name;

  /// `session` (until the conversation ends), `process` (until Canoa closes, or until [expiresIn] runs out) or `stored` (in a store).
  final String kept;

  /// The conversation a `session` row belongs to.
  final String? session;

  /// Seconds the host said this has left when it listed it; null when it lasts as long as it is kept.
  final int? expiresIn;

  /// Whether another program wrote it: an entry of the operating system's store that Canoa lists and reads but did not make.
  final bool foreign;

  /// What the store says of a [foreign] entry besides its name, such as the user name of a credential.
  final String? summary;

  /// Whether forgetting it reaches where it is kept. False for an entry of a provider that lists and keeps nothing: it is shown, and
  /// there is nothing here to forget it from.
  final bool canForget;

  /// Whether another entry holds the same vault with another content: the two are copies that differ.
  final bool copy;

  String get key => '$provider/$name';

  static SecretRow? parse(Object? json) {
    if (json is! Map) return null;
    final provider = json['provider'], name = json['name'], kept = json['kept'];
    if (provider is! String || name is! String || kept is! String) return null;
    return SecretRow(
      provider: provider,
      name: name,
      kept: kept,
      session: json['session'] as String?,
      expiresIn: json['expires_in'] is int ? json['expires_in'] as int : null,
      foreign: json['foreign'] == true,
      summary: json['summary'] is String ? json['summary'] as String : null,
      canForget: json['can_forget'] != false,
      copy: json['copy'] == true,
    );
  }
}

/// A way to keep what is typed, as the host offers it.
final class SecretKeep {
  const SecretKeep(this.id, this.label);

  final String id, label;
}

/// A machine of the host's network that says it shares vaults. Anybody there can say so: it is a place to try, and nothing is proven.
final class NearbyVault {
  const NearbyVault({required this.provider, required this.name, required this.settings});

  /// The provider an entry for it is of.
  final String provider;

  /// What the machine calls itself.
  final String name;

  /// The settings such an entry starts with.
  final Map<String, Object?> settings;

  static NearbyVault? parse(Object? json) {
    if (json is! Map || json['provider'] is! String || json['name'] is! String || json['settings'] is! Map) return null;
    return NearbyVault(provider: json['provider']! as String, name: json['name']! as String, settings: (json['settings']! as Map).cast<String, Object?>());
  }
}

/// Whether machines of the host's network can be looked for when an entry of a provider is set up: [no], when the person [asked] for it,
/// or [always].
enum LooksNearby { no, asked, always }

/// A provider the host offers, with the settings its entries take: a JSON Schema and the guatiao-intake form that says how to draw it.
final class SecretProviderInfo {
  const SecretProviderInfo({
    required this.id,
    required this.title,
    required this.description,
    required this.origin,
    required this.canStore,
    required this.needsPerson,
    required this.schema,
    required this.form,
    this.nearby = LooksNearby.no,
  });

  final String id, title, origin;
  final String? description;
  final bool canStore, needsPerson;
  final Map<String, Object?> schema, form;
  final LooksNearby nearby;

  /// Whether an entry of it has anything to set up.
  bool get hasSettings => schema['properties'] is Map && (schema['properties']! as Map).isNotEmpty;

  static SecretProviderInfo? parse(Object? json) {
    if (json is! Map || json['id'] is! String) return null;
    Map<String, Object?> map(Object? value) => value is Map ? value.cast<String, Object?>() : const {};
    return SecretProviderInfo(
      id: json['id']! as String,
      title: json['title'] is String ? json['title']! as String : json['id']! as String,
      description: json['description'] as String?,
      origin: json['origin'] is String ? json['origin']! as String : '',
      canStore: json['can_store'] == true,
      needsPerson: json['needs_person'] == true,
      schema: map(json['schema']),
      form: map(json['form']),
      nearby: switch (json['nearby']) {
        'always' => LooksNearby.always,
        'asked' => LooksNearby.asked,
        _ => LooksNearby.no,
      },
    );
  }
}

/// Whether a provider entry can be read now, as the host says it: `unlocked`, `locked` (it will answer once unlocked) or `unavailable`
/// (it cannot answer on this host).
final class SecretLock {
  const SecretLock({required this.state, this.why, this.takesSecret = false, this.makesStore = false, this.unlockWith});

  final String state;

  /// Why it is not unlocked, in the host's words, which never hold a secret.
  final String? why;

  /// Whether the host can give it a password: otherwise it asks the person in a prompt of its own.
  final bool takesSecret;

  /// Whether there is no vault yet and the password it is unlocked with makes it.
  final bool makesStore;

  /// The secret another entry gives that unlocks it without asking, written `entry:name`.
  final String? unlockWith;

  bool get locked => state == 'locked';
  bool get unavailable => state == 'unavailable';

  static SecretLock? parse(Object? json) {
    if (json is! Map || json['state'] is! String) return null;
    return SecretLock(
      state: json['state']! as String,
      why: json['why'] is String ? json['why']! as String : null,
      takesSecret: json['takes_secret'] == true,
      makesStore: json['makes_store'] == true,
      unlockWith: json['unlock_with'] is String ? json['unlock_with']! as String : null,
    );
  }
}

/// A provider entry of the host's `[secrets.providers]`, or one it has without being told, and what its provider can do.
final class SecretEntry {
  const SecretEntry({
    required this.name,
    required this.provider,
    required this.title,
    required this.canStore,
    required this.canList,
    required this.needsPerson,
    this.keep,
    this.settings = const {},
    this.from = const {},
    this.lock,
    this.knownAs,
    this.layer,
    this.overrides,
    this.off = false,
  });

  final String name, provider, title;
  final bool canStore, canList, needsPerson;
  final String? keep;

  /// Whether it can be read now; null for an entry whose provider cannot be locked.
  final SecretLock? lock;

  /// What the machine it asks knows this host by, which is what lets it in there; null for an entry that names no machine.
  final String? knownAs;

  /// The provider's own settings as the entry holds them: plain data, never a secret.
  final Map<String, Object?> settings;

  /// The settings that are another entry's secret, by the setting's name.
  final Map<String, SecretSource> from;

  /// The layer of canoa.cfg that gives it, when the person's own file does not.
  final String? layer;

  /// The other layer whose entry of this name the person's own replaces.
  final String? overrides;

  /// Whether it is switched off.
  final bool off;

  /// Whether the person set it up (it has a name of their own), and not one the host has without being told.
  bool get setUp => name != provider;

  /// Whether a value can be set in it by hand: it keeps what it is given, or it is asked in the app and kept in memory. One that is
  /// switched off takes none.
  bool get acceptsValues => !(off && setUp) && (canStore || needsPerson);
}

final class SecretsListing {
  const SecretsListing({required this.rows, required this.keeps, this.unread = const {}});

  final List<SecretRow> rows;
  final List<SecretKeep> keeps;

  /// The entries whose names could not be read, and why, in the host's words.
  final Map<String, String> unread;
}

/// A secret being set: the host asks for the value in a form sealed to this app's key, and says how it ended.
class SecretSet extends ChangeNotifier {
  SecretSet({required this.provider, required this.name, this.onCancel});

  final String provider, name;

  /// Ends what the host is doing, which closing its link does.
  final void Function()? onCancel;

  SealedSignInAsk? asking;
  bool done = false;
  String? problem;
  bool cancelled = false;
  Completer<AcpSecretRequestReply>? _reply;

  bool get running => !done && problem == null && !cancelled;

  /// Puts [request] to the person; completes with their sealed answer, or cancelled when they give up.
  Future<AcpSecretRequestReply> ask(SealedSignInAsk request) {
    if (!running) return Future.value(const AcpSecretCancelled());
    final before = _reply;
    if (before != null && !before.isCompleted) before.complete(const AcpSecretCancelled());
    final reply = _reply = Completer();
    asking = request;
    notifyListeners();
    return reply.future;
  }

  void complete() {
    if (!running) return;
    done = true;
    asking = null;
    notifyListeners();
  }

  void fail(String why) {
    if (!running) return;
    problem = why;
    asking = null;
    if (_reply case final waiting? when !waiting.isCompleted) waiting.complete(const AcpSecretCancelled());
    notifyListeners();
  }

  /// The person's answer to [asking]; the host is told once.
  void answer(AcpSecretRequestReply reply) {
    final waiting = _reply;
    if (waiting == null || waiting.isCompleted) return;
    asking = null;
    waiting.complete(reply);
    notifyListeners();
  }

  /// Gives up: what is asked is cancelled and the host is told to stop.
  void cancel() {
    if (!running) return;
    cancelled = true;
    asking = null;
    if (_reply case final waiting? when !waiting.isCompleted) waiting.complete(const AcpSecretCancelled());
    onCancel?.call();
    notifyListeners();
  }
}

/// What the app asks of the host about its secrets. A list holds no value; [reveal] is the one call that answers one.
abstract interface class SecretsHost {
  Future<SecretsListing> list();

  /// The provider entries and what each can do.
  Future<List<SecretEntry>> entries();

  /// The providers this host offers and the settings an entry of each takes.
  Future<List<SecretProviderInfo>> providers();

  /// Sets up the entry [name] of [provider]. The settings are plain data; a secret one is given in [from] instead, as the secret another
  /// entry holds, and the host never writes a secret down.
  Future<void> configure({required String name, required String provider, Map<String, Object?> settings = const {}, Map<String, SecretSource> from = const {}});

  /// Takes the entry [name] away.
  Future<void> removeEntry(String name);

  /// Switches the entry [name] on or off, in the person's own canoa.cfg alone.
  Future<void> switchEntry(String name, {required bool on});

  /// The machines of the host's network that say now that they share vaults and are no entry yet. The host listens while this is asked,
  /// for a few seconds, and at no other time.
  Future<List<NearbyVault>> nearby();

  /// Sets whether the network is looked at each time such an entry is set up.
  Future<void> lookNearby({required bool always});

  /// The value of [name] in [provider]'s entry, for the person who asked to see it.
  Future<String> reveal(String provider, String name);

  /// Forgets what the host holds as [name] in [provider]'s entry; whether it held any.
  Future<bool> forget(String provider, String name);

  /// Sets [name] in [provider]'s entry: the host asks for the value in a form only it and this app can read.
  SecretSet set({required String provider, required String name});

  /// Unlocks the entry [provider]: with what the host holds, and when it holds nothing the host asks for the password in a form only it
  /// and this app can read.
  SecretSet unlock({required String provider});

  /// The scopes each shared secret may be read by, from the secret's id (the one `{secret:ID}` names) to `host`, `account:NAME`,
  /// `session:ID`, `account:*`, `session:*` or `*`. Never a value.
  Future<Map<String, List<String>>> shares();

  /// Shares the secret [id] with [scopes] besides its owners; an empty list takes the sharing away. The host reads it when it starts.
  Future<void> share(String id, List<String> scopes);
}

/// The prefix of the name a secret of the host's store is listed under; what follows is the id `{secret:ID}` names.
const String storedSecretPrefix = 'accounts/secret:';

/// How long a set may wait for the person: the host gives up on a question after four minutes.
const Duration secretSetWait = Duration(minutes: 11);

/// The host's secrets over its control channel: this process's own link asks.
final class ControlSecretsHost implements SecretsHost {
  ControlSecretsHost(this._control, {DateTime Function()? now}) : _now = now ?? DateTime.now;

  final HostControl _control;
  final DateTime Function() _now;

  Future<Object?> _call(String method, Map<String, Object?> params) async => (await _control.ready(wait: false)).call(method, params);

  @override
  Future<SecretsListing> list() async {
    final result = await _call('secrets/list', const {});
    final map = result is Map ? result : const {};
    return SecretsListing(
      rows: [if (map['secrets'] case final List<Object?> rows) for (final each in rows) ?SecretRow.parse(each)],
      keeps: [
        if (map['keeps'] case final List<Object?> keeps)
          for (final each in keeps)
            if (each is Map && each['id'] is String && each['label'] is String) SecretKeep(each['id']! as String, each['label']! as String),
      ],
      unread: {
        if (map['unread'] case final List<Object?> unread)
          for (final each in unread)
            if (each is Map && each['provider'] is String && each['why'] is String) each['provider']! as String: each['why']! as String,
      },
    );
  }

  @override
  Future<List<SecretEntry>> entries() async {
    final result = await _call('secrets/providers', const {});
    final map = result is Map ? result : const {};
    final titles = <String, Map<Object?, Object?>>{
      if (map['providers'] case final List<Object?> providers)
        for (final each in providers)
          if (each is Map && each['id'] is String) each['id']! as String: each,
    };
    return [
      if (map['entries'] case final List<Object?> entries)
        for (final each in entries)
          if (each is Map && each['name'] is String && each['provider'] is String)
            SecretEntry(
              name: each['name']! as String,
              provider: each['provider']! as String,
              title: (titles[each['provider']]?['title'] as String?) ?? each['provider']! as String,
              canStore: titles[each['provider']]?['can_store'] == true,
              canList: titles[each['provider']]?['can_list'] == true,
              needsPerson: titles[each['provider']]?['needs_person'] == true,
              keep: each['keep'] as String?,
              lock: SecretLock.parse(each['lock']),
              knownAs: each['known_as'] is String ? each['known_as']! as String : null,
              layer: each['layer'] is String ? each['layer']! as String : null,
              overrides: each['overrides'] is String ? each['overrides']! as String : null,
              off: each['off'] == true,
              settings: each['settings'] is Map ? (each['settings']! as Map).cast<String, Object?>() : const {},
              from: {
                if (each['from'] case final Map<Object?, Object?> taken)
                  for (final source in taken.entries)
                    if (source.key is String && source.value is Map && (source.value! as Map)['entry'] is String && (source.value! as Map)['name'] is String)
                      source.key! as String: SecretSource((source.value! as Map)['entry']! as String, (source.value! as Map)['name']! as String),
              },
            ),
    ];
  }

  @override
  Future<List<SecretProviderInfo>> providers() async {
    final result = await _call('secrets/providers', const {});
    final map = result is Map ? result : const {};
    return [if (map['providers'] case final List<Object?> providers) for (final each in providers) ?SecretProviderInfo.parse(each)];
  }

  @override
  Future<void> configure({required String name, required String provider, Map<String, Object?> settings = const {}, Map<String, SecretSource> from = const {}}) async {
    await _call('secrets/configure', {
      'name': name,
      'provider': provider,
      'settings': settings,
      'from': {for (final each in from.entries) each.key: {'entry': each.value.entry, 'name': each.value.name}},
    });
  }

  @override
  Future<void> removeEntry(String name) async {
    await _call('secrets/configure', {'name': name, 'remove': true});
  }

  @override
  Future<void> switchEntry(String name, {required bool on}) async {
    await _call('secrets/configure', {'name': name, 'enabled': on});
  }

  @override
  Future<List<NearbyVault>> nearby() async {
    final result = await _call('secrets/nearby', const {});
    final found = result is Map ? result['nearby'] : null;
    return [if (found is List<Object?>) for (final each in found) ?NearbyVault.parse(each)];
  }

  @override
  Future<void> lookNearby({required bool always}) async {
    await _call('secrets/look_nearby', {'always': always});
  }

  @override
  Future<String> reveal(String provider, String name) async {
    final result = await _call('secrets/reveal', {'provider': provider, 'name': name});
    final value = result is Map ? result['value'] : null;
    if (value is! String) throw const ControlFailed(-32002, 'the host did not answer with a value');
    return value;
  }

  @override
  Future<bool> forget(String provider, String name) async {
    final result = await _call('secrets/forget', {'provider': provider, 'name': name});
    return result is Map && result['forgot'] == true;
  }

  @override
  Future<Map<String, List<String>>> shares() async {
    final result = await _call('secret_shares/list', const {});
    final shared = result is Map ? result['shared'] : null;
    return {
      if (shared is List<Object?>)
        for (final each in shared)
          if (each is Map && each['id'] is String && each['share_with'] is List) each['id']! as String: [for (final scope in each['share_with']! as List) '$scope'],
    };
  }

  @override
  Future<void> share(String id, List<String> scopes) async {
    await _call('secret_shares/set', {'id': id, 'share_with': scopes});
  }

  @override
  SecretSet set({required String provider, required String name}) => _onLink('secrets/set', {'provider': provider, 'name': name}, (close) => SecretSet(provider: provider, name: name, onCancel: close));

  @override
  SecretSet unlock({required String provider}) => _onLink('secrets/unlock', {'provider': provider}, (close) => SecretSet(provider: provider, name: '', onCancel: close));

  /// Runs [method] on a link of its own, which carries the host's form to the person and ends the request when it closes.
  SecretSet _onLink(String method, Map<String, Object?> params, SecretSet Function(void Function() close) make) {
    ControlClient? client;
    final run = make(() => unawaited(client?.close()));
    unawaited(() async {
      try {
        // A link of its own: closing it is how the host is told to stop.
        client = await _control.open(wait: false);
        if (!run.running) return;
        final secrets = await client!.linkSecrets();
        await client!.call(
          method,
          params,
          ControlListener(onRequest: (asked, form) => _asked(run, secrets, asked, form)),
          secretSetWait,
        );
        run.complete();
      } on ControlFailed catch (error) {
        run.fail(error.message);
      } on Object catch (error) {
        // A cancel closes the link, which ends the request with an error that is not news.
        if (run.running) run.fail('$error');
      } finally {
        unawaited(client?.close());
      }
    }());
    return run;
  }

  Future<Object?> _asked(SecretSet run, LinkSecretIdentity? secrets, String method, Map<String, Object?> params) async {
    if (method != acpSecretRequestMethod) throw StateError('the caller answers no $method');
    final asked = await openSealedAsk(secrets, params, () => _now().millisecondsSinceEpoch ~/ 1000);
    if (asked == null) return const AcpSecretCancelled().toJson();
    return (await run.ask(asked)).toJson();
  }
}
