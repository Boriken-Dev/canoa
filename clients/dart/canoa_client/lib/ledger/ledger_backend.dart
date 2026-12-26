/// Where the ledger is kept: one JSON document, read whole and written whole.
abstract interface class LedgerBackend {
  /// The document, or null when none was written yet.
  Future<String?> read();
  Future<void> write(String document);

  /// Where it is, for a person to find.
  String get location;
}

/// Kept only while the app runs.
final class MemoryLedgerBackend implements LedgerBackend {
  String? document;

  @override
  Future<String?> read() async => document;

  @override
  Future<void> write(String document) async => this.document = document;

  @override
  String get location => 'memory only';
}
