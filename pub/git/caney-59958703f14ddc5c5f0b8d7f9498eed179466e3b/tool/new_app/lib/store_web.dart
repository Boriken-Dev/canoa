import 'package:caney/shell.dart' show SyncLayoutStore;
import 'package:caney/web.dart';

typedef OpenStore = SyncLayoutStore Function(String name);

/// This browser's storage, under names that no other app of the same address has.
OpenStore openStores() =>
    (name) => browserLayoutStore('new_app.$name');
