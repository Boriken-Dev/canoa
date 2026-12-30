import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../l10n/app_text.dart';
import 'secrets_controller.dart';
import 'secrets_host.dart';

/// The machines of the host's network that say they share vaults, for an entry of [provider]: looked for when the person presses the
/// button, or as this opens when they chose that. Pressing one gives its settings to [onChosen]; nothing is connected to.
class NearbyVaults extends StatefulWidget {
  const NearbyVaults({super.key, required this.controller, required this.provider, required this.onChosen});

  final SecretsController controller;
  final SecretProviderInfo provider;
  final ValueChanged<NearbyVault> onChosen;

  @override
  State<NearbyVaults> createState() => _NearbyVaultsState();
}

class _NearbyVaultsState extends State<NearbyVaults> {
  late bool _always = widget.provider.nearby == LooksNearby.always;
  bool _looking = false;
  List<NearbyVault>? _found;
  String? _problem;

  @override
  void initState() {
    super.initState();
    if (_always) unawaited(_look());
  }

  Future<void> _look() async {
    if (_looking) return;
    setState(() {
      _looking = true;
      _problem = null;
    });
    final (:found, :problem) = await widget.controller.nearby();
    if (!mounted) return;
    setState(() {
      _looking = false;
      _found = [for (final each in found) if (each.provider == widget.provider.id) each];
      _problem = problem;
    });
  }

  Future<void> _setAlways(bool always) async {
    setState(() => _always = always);
    final problem = await widget.controller.lookNearby(always: always);
    if (!mounted || problem == null) return;
    setState(() {
      _always = !always;
      _problem = problem;
    });
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final found = _found;
    return Column(key: const Key('secrets-nearby'), crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      const SizedBox(height: 8),
      Align(
        alignment: AlignmentDirectional.centerStart,
        child: OutlinedButton.icon(
          key: const Key('secrets-nearby-look'),
          onPressed: _looking ? null : () => unawaited(_look()),
          icon: _looking ? const SizedBox.square(dimension: 16, child: CircularProgressIndicator(strokeWidth: 2)) : const Icon(Icons.search),
          label: Text(context.t(_looking ? 'secrets.nearby.looking' : 'secrets.nearby.look')),
        ),
      ),
      if (_problem case final problem?)
        Padding(
          padding: const EdgeInsets.only(top: 8),
          child: SelectableText(problem, key: const Key('secrets-nearby-problem'), style: TextStyle(color: theme.colorScheme.error)),
        )
      else if (found != null && found.isEmpty && !_looking)
        Padding(padding: const EdgeInsets.only(top: 8), child: Text(context.t('secrets.nearby.none'), key: const Key('secrets-nearby-none'))),
      if (found != null && found.isNotEmpty) ...[
        for (final each in found)
          ListTile(
            key: Key('secrets-nearby ${each.settings.values.join(' ')}'),
            dense: true,
            contentPadding: EdgeInsets.zero,
            leading: const Icon(Icons.computer),
            title: Text(each.name, maxLines: 1, overflow: TextOverflow.ellipsis),
            subtitle: Text(each.settings.values.join(' '), maxLines: 1, overflow: TextOverflow.ellipsis),
            onTap: () => widget.onChosen(each),
          ),
        Text(context.t('secrets.nearby.unproven'), style: theme.textTheme.bodySmall),
      ],
      SwitchListTile(
        key: const Key('secrets-nearby-always'),
        dense: true,
        contentPadding: EdgeInsets.zero,
        title: Text(context.t('secrets.nearby.always')),
        subtitle: Text(context.t('secrets.nearby.always.help')),
        value: _always,
        onChanged: (always) => unawaited(_setAlways(always)),
      ),
    ]);
  }
}
