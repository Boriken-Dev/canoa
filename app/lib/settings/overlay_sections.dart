import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../brand.dart';
import '../l10n/app_text.dart';
import '../setup/setup_controller.dart';
import '../voice/host_speech.dart';
import 'settings_row.dart';

/// What this build is: the app's version, the publisher and, when the host reports it, each engine it carries with its release and
/// what it was built for.
class AboutSection extends StatefulWidget {
  const AboutSection({super.key, this.version = '', this.host, this.setup, this.onSetup});

  final String version;

  /// The host's speech providers, which say the engine behind each.
  final HostSpeechCatalog? host;

  /// What the host needs set up, and the way to the page that answers it.
  final SetupController? setup;
  final VoidCallback? onSetup;

  @override
  State<AboutSection> createState() => _AboutSectionState();
}

class _AboutSectionState extends State<AboutSection> {
  @override
  void initState() {
    super.initState();
    final host = widget.host;
    if (host != null && !host.loaded) unawaited(host.refresh());
  }

  @override
  Widget build(BuildContext context) {
    final host = widget.host;
    return ListenableBuilder(
      listenable: Listenable.merge([?host, ?widget.setup]),
      builder: (context, _) => SettingsGroup(children: [
        SettingsRow(
          title: Brand.name,
          description: 'A client for agents and the tools they use',
          control: Text(widget.version.isEmpty ? 'development build' : widget.version, key: const Key('about-version')),
        ),
        const SettingsRow(title: 'Publisher', description: 'Boriken Dev, boriken.dev'),
        SettingsRow(
          key: const Key('about-licences'),
          title: context.t('about.licences'),
          description: context.t('about.licences.what'),
          control: OutlinedButton(
            key: const Key('about-licences-open'),
            onPressed: () => showLicensePage(context: context, applicationName: Brand.name, applicationVersion: widget.version),
            child: Text(context.t('about.licences.open')),
          ),
        ),
        if (widget.setup case final setup?)
          SettingsRow(
            key: const Key('about-setup'),
            title: context.t('setup.about.title'),
            description: setup.state.unmet.isEmpty ? context.t('setup.about.none') : context.t('setup.about.waiting', {'count': '${setup.state.unmet.length}'}),
            control: widget.onSetup == null ? null : OutlinedButton(key: const Key('about-setup-open'), onPressed: widget.onSetup, child: Text(context.t('setup.about.open'))),
          ),
        for (final provider in host?.providers ?? const <HostSpeechProvider>[])
          if (provider.version != null)
            SettingsRow(
              key: Key('about-engine-${provider.name}'),
              title: context.t(provider.builtFor == null ? 'about.engine' : 'about.engine_built', {
                'engine': provider.title,
                'version': provider.version,
                'target': provider.builtFor,
              }),
            ),
      ]),
    );
  }
}
