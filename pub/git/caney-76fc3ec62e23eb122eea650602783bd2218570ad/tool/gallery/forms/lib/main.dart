import 'dart:async';

import 'package:caney/appearance.dart';
import 'package:caney_forms/caney_forms.dart';
import 'package:material_ui/material_ui.dart';

void main() => runApp(const FormsGallery());

class FormsGallery extends StatefulWidget {
  const FormsGallery({super.key});

  @override
  State<FormsGallery> createState() => _FormsGalleryState();
}

class _FormsGalleryState extends State<FormsGallery> {
  final _appearance = Appearance(
    looks: BasicLooks.all,
    words: const WordPack(strings: {'en': {}, 'es': {}}),
  );
  final _inline = FormModel(schema: schema);

  @override
  void dispose() {
    _inline.dispose();
    _appearance.dispose();
    super.dispose();
  }

  Future<void> _open(BuildContext context) async {
    final draft = FormModel(schema: schema);
    try {
      await showCaneyFormDialog(
        context,
        title: 'Edit connection',
        builder: (_) => CaneyForm(
          model: draft,
          folders: const ['/library', '/shared'],
          proposePath: _propose,
          onSave: _save,
        ),
      );
    } finally {
      draft.dispose();
    }
  }

  Map<String, String> _save(FormModel model) =>
      model.read('name') == 'reserved' ? {'name': 'This name is in use.'} : {};

  /// The output file follows the connection's name until another is written.
  String? _propose(String path, Map<String, Object?> draft) {
    final name = draft['name'];
    return path == 'output' ? '${name ?? 'connection'}.conf' : null;
  }

  @override
  Widget build(BuildContext context) => AppearanceBuilder(
    appearance: _appearance,
    builder: (context, look) => MaterialApp(
      theme: look.theme,
      darkTheme: look.darkTheme,
      themeMode: look.themeMode,
      locale: look.locale,
      supportedLocales: look.supportedLocales,
      localizationsDelegates: look.localizationsDelegates,
      builder: look.builder,
      home: Scaffold(
        appBar: AppBar(
          title: const Text('Forms'),
          actions: [AppearanceButton(appearance: _appearance)],
        ),
        body: Builder(
          builder: (context) => ListView(
            padding: const EdgeInsets.all(24),
            children: [
              Align(
                alignment: AlignmentDirectional.centerStart,
                child: OutlinedButton(
                  onPressed: () => unawaited(_open(context)),
                  child: const Text('Open form dialog'),
                ),
              ),
              const SizedBox(height: 24),
              CaneyForm(
                model: _inline,
                folders: const ['/library', '/shared'],
                proposePath: _propose,
                onSave: _save,
              ),
            ],
          ),
        ),
      ),
    ),
  );
}

const schema = {
  'type': 'object',
  'required': ['output'],
  'properties': {
    'name': {'type': 'string', 'title': 'Connection name'},
    'config': {'type': 'string', 'format': 'file-path', 'title': 'Config file'},
    'output': {
      'type': 'string',
      'format': 'new-file-path',
      'title': 'Output file',
    },
    'library': {'type': 'string', 'format': 'folder-path', 'title': 'Library'},
    'access': {
      'type': 'object',
      'title': 'Credentials',
      'x-variant-tag': 'kind',
      'oneOf': [
        {
          'title': 'Password',
          'type': 'object',
          'required': ['kind'],
          'properties': {
            'kind': {'const': 'inline'},
            'secret': {
              'type': 'string',
              'format': 'new-password',
              'x-sensitive': true,
              'title': 'Password',
            },
          },
        },
        {
          'title': 'File reference',
          'type': 'object',
          'required': ['kind'],
          'properties': {
            'kind': {'const': 'reference'},
            'path': {
              'type': 'string',
              'format': 'file-path',
              'title': 'Secret file',
            },
          },
        },
      ],
    },
  },
};
