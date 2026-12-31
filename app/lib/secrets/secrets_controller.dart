import 'dart:async';

import 'package:flutter/foundation.dart';

import '../desktop/control_client.dart';
import '../forms/form_types.dart' show SecretSource;
import 'secrets_host.dart';

/// The secrets table's state: what the host holds, which value the person asked to see, and what is running. A value is held here only
/// while it is shown, and goes when it is hidden, forgotten or the row is gone.
class SecretsController extends ChangeNotifier {
  SecretsController({required this.host});

  final SecretsHost host;

  List<SecretRow> rows = const [];
  List<SecretKeep> keeps = const [];

  /// The vaults whose names could not be read, and why.
  Map<String, String> unread = const {};
  List<SecretEntry> entries = const [];
  List<SecretProviderInfo> providers = const [];

  /// The scopes each shared secret may be read by, from its id.
  Map<String, List<String>> shares = const {};
  bool loading = false;

  /// The vault (a provider entry's name) the page shows; null shows all of them.
  String? vault;

  /// Why the last call failed, in the host's words, which never hold a value.
  String? problem;
  final _shown = <String, String>{};

  /// What the person asked to see, by row key; the host's answer to `secrets/reveal`.
  String? shown(SecretRow row) => _shown[row.key];

  Future<void> refresh() async {
    loading = true;
    notifyListeners();
    try {
      // Asked together: a vault that does not answer holds each question up as long.
      final asked = (host.list(), host.entries(), host.providers(), host.shares());
      await Future.wait<Object?>([asked.$1, asked.$2, asked.$3, asked.$4]);
      final listing = await asked.$1;
      final entries = await asked.$2;
      providers = await asked.$3;
      shares = await asked.$4;
      rows = listing.rows;
      keeps = listing.keeps;
      unread = listing.unread;
      this.entries = entries;
      if (vault != null && !entries.any((entry) => entry.name == vault)) vault = null;
      problem = null;
      _shown.removeWhere((key, _) => !rows.any((row) => row.key == key));
    } on ControlFailed catch (error) {
      problem = error.message;
    } on Object catch (error) {
      problem = '$error';
    } finally {
      loading = false;
      notifyListeners();
    }
  }

  /// Shows the vault [name], or all of them when it is null.
  void select(String? name) {
    if (vault == name) return;
    vault = name;
    notifyListeners();
  }

  /// The entry of the vault the page shows, or null when it shows all of them.
  SecretEntry? get chosen => vault == null ? null : entries.where((entry) => entry.name == vault).firstOrNull;

  /// The secrets of the vault the page shows, or every secret.
  List<SecretRow> get visible => vault == null ? rows : [for (final row in rows) if (row.provider == vault) row];

  /// The vaults the page shows that could not be read, and why. A locked one says so where its lock is shown.
  Map<String, String> get visibleUnread => {
    for (final MapEntry(:key, :value) in unread.entries)
      if (vault == null || (vault == key && !(chosen?.lock?.locked ?? false))) key: value,
  };

  /// How many secrets the vault [name] holds.
  int countIn(String name) => rows.where((row) => row.provider == name).length;

  /// The provider the vault [entry] is an entry of, as the host describes it.
  SecretProviderInfo? infoOf(SecretEntry entry) => providers.where((each) => each.id == entry.provider).firstOrNull;

  /// Asks the host for the value of [row], or hides it when it is shown.
  Future<void> toggle(SecretRow row) async {
    if (_shown.remove(row.key) != null) {
      notifyListeners();
      return;
    }
    try {
      _shown[row.key] = await host.reveal(row.provider, row.name);
      problem = null;
    } on ControlFailed catch (error) {
      problem = error.message;
    } on Object catch (error) {
      problem = '$error';
    }
    notifyListeners();
  }

  Future<void> forget(SecretRow row) async {
    try {
      await host.forget(row.provider, row.name);
      _shown.remove(row.key);
      problem = null;
    } on ControlFailed catch (error) {
      problem = error.message;
    } on Object catch (error) {
      problem = '$error';
    }
    await refresh();
  }

  /// The id of the secret [row] is, when it is one the host's own parts name by id (`{secret:ID}`); null for any other row.
  String? shareableId(SecretRow row) => row.name.startsWith(storedSecretPrefix) && row.name.length > storedSecretPrefix.length ? row.name.substring(storedSecretPrefix.length) : null;

  /// Shares the secret [id] with [scopes], and reads the list again. The host's reason when it will not, or null when it did.
  Future<String?> share(String id, List<String> scopes) async {
    try {
      await host.share(id, scopes);
    } on ControlFailed catch (error) {
      return error.message;
    } on Object catch (error) {
      return '$error';
    }
    await refresh();
    return null;
  }

  /// Sets [name] in the entry [provider]: the host asks for the value, sealed. The table is read again when it ends.
  SecretSet set({required String provider, required String name}) {
    final run = host.set(provider: provider, name: name);
    void ended() {
      if (run.running) return;
      run.removeListener(ended);
      unawaited(refresh());
    }

    run.addListener(ended);
    return run;
  }

  /// Unlocks the entry [provider]: the host opens it with what it holds, or asks for the password, sealed. The table is read again when it
  /// ends, so the state shown is the host's.
  SecretSet unlock({required String provider}) {
    final run = host.unlock(provider: provider);
    void ended() {
      if (run.running) return;
      run.removeListener(ended);
      unawaited(refresh());
    }

    run.addListener(ended);
    return run;
  }

  /// Sets up the entry [name] of [provider] and reads the list again. The host's reason when it will not, or null when it did.
  Future<String?> configure({required String name, required String provider, Map<String, Object?> settings = const {}, Map<String, SecretSource> from = const {}}) async {
    try {
      await host.configure(name: name, provider: provider, settings: settings, from: from);
    } on ControlFailed catch (error) {
      return error.message;
    } on Object catch (error) {
      return '$error';
    }
    await refresh();
    return null;
  }

  /// The machines of the host's network that say they share vaults, and why they could not be looked for.
  Future<({List<NearbyVault> found, String? problem})> nearby() async {
    try {
      return (found: await host.nearby(), problem: null);
    } on ControlFailed catch (error) {
      return (found: const <NearbyVault>[], problem: error.message);
    } on Object catch (error) {
      return (found: const <NearbyVault>[], problem: '$error');
    }
  }

  /// Sets whether the network is looked at each time a vault of another machine is set up, and reads the list again. The host's reason
  /// when it will not, or null when it did.
  Future<String?> lookNearby({required bool always}) async {
    try {
      await host.lookNearby(always: always);
    } on ControlFailed catch (error) {
      return error.message;
    } on Object catch (error) {
      return '$error';
    }
    await refresh();
    return null;
  }

  /// Takes the entry [name] away, and reads the list again.
  Future<void> removeEntry(String name) async {
    try {
      await host.removeEntry(name);
      problem = null;
    } on ControlFailed catch (error) {
      problem = error.message;
    } on Object catch (error) {
      problem = '$error';
    }
    await refresh();
  }

  /// Switches the entry [name] on or off, and reads the list again.
  Future<void> switchEntry(String name, {required bool on}) async {
    try {
      await host.switchEntry(name, on: on);
      problem = null;
    } on ControlFailed catch (error) {
      problem = error.message;
    } on Object catch (error) {
      problem = '$error';
    }
    await refresh();
  }

  /// The entries a value can be set in by hand.
  List<SecretEntry> get settable => [for (final entry in entries) if (entry.acceptsValues) entry];
}
