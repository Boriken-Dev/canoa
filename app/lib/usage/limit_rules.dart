import 'dart:async';

import 'package:canoa_client/usage/limit_models.dart';
import 'package:flutter/foundation.dart';

import '../desktop/control_client.dart' show ControlFailed, linkEnded;
import '../settings/advanced_config.dart';

export 'package:canoa_client/usage/limit_models.dart';

/// The limits of the host: what each says now (`limits/state`) and the entries of `[host.usage.limits]` the person's own file holds,
/// which are added, changed and removed through the host's configuration store as `config/advanced_set` does for any table.
class LimitsController extends ChangeNotifier implements LimitsLink {
  LimitsController(this._call, this._config);

  final LimitsCall _call;
  final AdvancedConfig _config;
  bool _disposed = false, _loaded = false, _loading = false;
  List<LimitRow> _rows = const [];
  String? _problem;

  /// The path of the table in canoa.cfg.
  static const path = ['host', 'usage', 'limits'];

  List<LimitRow> get rows => _rows;
  bool get loaded => _loaded;
  bool get loading => _loading;

  /// Why the limits could not be read, in the host's words.
  String? get problem => _problem;

  /// What the person's own file holds of each limit, by name, as the form edits it.
  Map<String, Map<String, Object?>> get own {
    for (final table in _config.tables) {
      if (table.id == path.join('.')) return table.ownEntries;
    }
    return const {};
  }

  /// The names of limits a lower layer gives, which are shown and not edited from here.
  Set<String> get inherited {
    for (final table in _config.tables) {
      if (table.id == path.join('.')) return table.inherited.keys.toSet();
    }
    return const {};
  }

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }

  @override
  void notifyListeners() {
    if (!_disposed) super.notifyListeners();
  }

  /// Reads the limits and the person's entries again.
  Future<void> refresh() async {
    _loading = true;
    notifyListeners();
    try {
      _rows = await state();
      _problem = null;
      await _config.load();
    } on ControlFailed catch (error) {
      _problem = error.message;
    } on StateError catch (error) {
      // The link ended: the rows held stay, and are read again once it is back.
      if (!linkEnded(error)) rethrow;
    } finally {
      _loaded = true;
      _loading = false;
      notifyListeners();
    }
  }

  /// Makes the limit [name] hold [entry] in the person's own file, as a new limit or a change. Null when it was written, else the
  /// host's words.
  Future<String?> save(String name, Map<String, Object?> entry) async {
    final refused = await _config.set([...path, name], entry);
    if (refused == null) await refresh();
    return refused;
  }

  /// Takes the limit [name] out of the person's own file. Null when it was, else the host's words.
  Future<String?> remove(String name) async {
    final refused = await _config.set([...path, name], null);
    if (refused == null) await refresh();
    return refused;
  }

  @override
  Future<List<LimitRow>> state() async {
    final answer = await _call('limits/state', const {});
    final raw = answer is Map ? answer['limits'] : null;
    return [if (raw is List) for (final each in raw) if (each is Map) LimitRow.fromJson(each.cast<Object?, Object?>())];
  }

  /// Lets one turn through the stop of the limit [name], for [session] or any. Null when the host took it, else its words.
  @override
  Future<String?> allow(String name, {String? session}) async {
    try {
      await _call('limits/allow', {'name': name, 'session': ?session});
    } on ControlFailed catch (error) {
      return error.message;
    }
    return null;
  }
}
