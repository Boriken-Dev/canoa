import 'package:caney/shell.dart' show LayoutStore, MemoryLayoutStore;

/// Where nothing is kept on disk, the layout lasts while the app runs.
LayoutStore platformLayoutStore({String? configPath, String name = 'layout.json'}) => MemoryLayoutStore();
