import 'package:caney/appearance.dart';

/// The app's name and colour. A build is renamed without a change here: `--dart-define-from-file=brand.json`.
final brand = AppBrand.ofBuild(
  or: const AppBrand(
    name: 'New app',
    accent: '#2F5D8A',
    accentOnDark: '#8FB4D9',
  ),
);

/// The looks a person can choose, the app's own default first. For one of the app's own, add an `AppLook` here.
final looks = [BasicLooks.neutral, BasicLooks.paper, BasicLooks.slate];

/// The app's own words, in each language it speaks. caney's are under them.
const words = WordPack(
  strings: {
    'en': {
      'app.tasks': 'Tasks',
      'app.reports': 'Reports',
      'app.settings': 'Settings',
    },
    'es': {
      'app.tasks': 'Tareas',
      'app.reports': 'Informes',
      'app.settings': 'Ajustes',
    },
  },
);
