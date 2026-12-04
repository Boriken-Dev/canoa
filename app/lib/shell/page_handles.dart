import '../config/canoa_config.dart';

/// What the app asks of its Settings page once it is open. The page lives in a library the web build loads on first use, so
/// the app reaches it through this interface and never names its class.
abstract interface class SettingsHandle {
  /// Takes [config] as what the page shows, when it was changed somewhere else.
  void adopt(CanoaConfig config);

  /// Shows the section [id], when the page has it.
  void show(String id);
}

/// What the app asks of its Store page once it is open (a library the web build loads on first use).
abstract interface class StoreHandle {
  /// Takes [config] as what the page shows and reads what the host has installed again.
  Future<void> adopt(CanoaConfig config);
}
