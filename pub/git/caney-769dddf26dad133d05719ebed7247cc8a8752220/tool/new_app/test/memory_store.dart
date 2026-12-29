import 'package:caney/shell.dart';

/// What the app keeps under [name], for one test.
class MemoryStore implements SyncLayoutStore {
  MemoryStore(this.kept, this.name);

  final Map<String, String> kept;
  final String name;

  @override
  String? readNow() => kept[name];

  @override
  Future<String?> read() async => readNow();

  @override
  Future<void> write(String text) async => kept[name] = text;
}
