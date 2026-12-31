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
  final _sources = FormModel(
    schema: sourcesSchema,
    form: sourcesForm,
    value: sourcesValue(),
  );

  @override
  void dispose() {
    _inline.dispose();
    _sources.dispose();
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

  Map<String, String> _keepSources(FormModel model) => {
    if (model.read('name') == 'offline') '': 'The server is offline.',
    for (var i = 0; i < model.lengthOf('sources'); i++)
      if (model.read('sources[$i].address') == 'reserved')
        'sources[$i].address': 'Nothing answers there.',
  };

  Future<void> _sourcesDialog(BuildContext context) => showCaneyFormDialog(
    context,
    title: 'Server',
    builder: (_) => CaneyForm(model: _sources, onSave: _keepSources),
  );

  void _sourcesPage(BuildContext context) => unawaited(
    Navigator.of(context).push(
      MaterialPageRoute<void>(
        builder: (context) => Scaffold(
          appBar: AppBar(title: const Text('Server')),
          body: CaneyForm(
            model: _sources,
            fills: true,
            padding: const EdgeInsets.all(16),
            onSave: _keepSources,
          ),
        ),
      ),
    ),
  );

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
              const SizedBox(height: 12),
              Wrap(
                spacing: 8,
                runSpacing: 8,
                children: [
                  OutlinedButton(
                    onPressed: () => unawaited(_sourcesDialog(context)),
                    child: const Text('Sources on pages, in a dialog'),
                  ),
                  OutlinedButton(
                    onPressed: () => _sourcesPage(context),
                    child: const Text('Sources on pages, a page'),
                  ),
                ],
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

/// A list of a dozen entries, each with a list of its own, on pages.
const sourcesSchema = {
  'type': 'object',
  'properties': {
    'name': {'type': 'string', 'title': 'Server name'},
    // Written a line at a time, by its `widget: lines`.
    'allowed': {
      'type': 'array',
      'title': 'Allowed hosts',
      'description': 'One to a line.',
      'items': {'type': 'string'},
    },
    // Two short fields: an entry a line.
    'rules': {
      'type': 'array',
      'title': 'Access rules',
      'description': 'The first that matches decides.',
      'items': {
        'type': 'object',
        'required': ['match'],
        'properties': {
          'match': {
            'type': 'string',
            'title': 'Address',
            'description':
                'A host name, `*.example.com` for all under it, or `.*` for '
                'every address.',
          },
          'use': {
            'type': 'string',
            'title': 'Key',
            'description': 'Which key is shown to it.',
            'default': 'system',
          },
        },
      },
    },
    'sources': {
      'type': 'array',
      'title': 'Sources',
      'description': 'Where the channels come from.',
      'items': {
        'type': 'object',
        'required': ['name', 'address'],
        'properties': {
          'name': {'type': 'string', 'title': 'Name'},
          'kind': {
            'type': 'string',
            'title': 'Kind',
            'enum': ['aerial', 'network'],
            'x-enum-labels': {'aerial': 'Aerial', 'network': 'Network'},
          },
          'address': {'type': 'string', 'title': 'Address'},
          'user': {'type': 'string', 'title': 'User name'},
          'password': {
            'type': 'string',
            'title': 'Password',
            'x-sensitive': true,
          },
          'on': {'type': 'boolean', 'title': 'In use', 'default': true},
          'agents': {
            'type': 'array',
            'title': 'Recorders',
            'items': {
              'type': 'object',
              'properties': {
                'name': {'type': 'string', 'title': 'Name'},
                'folder': {'type': 'string', 'title': 'Folder'},
              },
            },
          },
        },
      },
    },
    'tls': {
      'type': 'object',
      'title': 'Certificates',
      'properties': {
        'certificate': {'type': 'string', 'title': 'Certificate file'},
        'key': {'type': 'string', 'title': 'Key file'},
      },
    },
  },
};

const sourcesForm = {
  'fields': {
    'sources': {
      'widget': 'pages',
      'rowTitle': 'name',
      // Several members: those that say something, joined by commas.
      'rowDetail': ['kind', 'address'],
      'form': {
        'fields': {
          'agents': {'widget': 'pages', 'rowTitle': 'name'},
        },
      },
    },
    'tls': {'widget': 'pages'},
    'allowed': {'widget': 'lines'},
  },
};

Map<String, Object?> sourcesValue() => {
  'name': 'Home',
  'rules': [
    {'match': '*.example.com', 'use': 'work'},
    {'match': '.*'},
  ],
  'sources': [
    for (final (i, name) in const [
      'Roof aerial',
      'Attic aerial',
      'Cable box',
      'Studio feed',
      'Garden camera',
      'Door camera',
      'Archive',
      'News relay',
      'Sports relay',
      'Kitchen radio',
      'Spare tuner',
      'A source with a name long enough to need two lines on a phone',
    ].indexed)
      {
        'name': name,
        'kind': i < 3 ? 'aerial' : 'network',
        'address': 'source-${i + 1}.local',
      },
  ],
};
