/// What a session was given of its profile: the host prepares it, and its answers to `initialize` and to a session request
/// report each part under `_meta["dev.boriken.canoa/profile"]`. `docs/configuration.md`, "Applying a profile", has the table.
library;

import 'package:caney/text.dart' show showHidden;
import 'package:material_ui/material_ui.dart';

import '../providers/provider_catalog.dart';

/// Where the host puts its report in an answer's `_meta`.
const hostProfileMeta = 'dev.boriken.canoa/profile';

/// Where `initialize` names the overlays a session starts with: a list of names, which only narrows what the host's profile lists.
const overlaysMeta = 'dev.boriken.canoa/overlays';

/// Where `initialize` names the loadout a session starts with: one of canoa.cfg's `[loadouts]`, which the host resolves once, when
/// the session starts.
const loadoutMeta = 'dev.boriken.canoa/loadout';

/// Where `initialize` names the profile a session starts with: one of canoa.cfg's `[profiles]`, whose model, effort, mode and
/// starting instructions the host makes the session's layer, and whose loadout is the one the session starts with unless it names one.
const presetMeta = 'dev.boriken.canoa/preset';

/// Where `initialize` says which kind of client this is (one of `clientKinds`): a session that names no loadout starts with the one
/// canoa.cfg's `[defaults.clients]` gives that kind, else `[defaults] loadout`.
const clientMeta = 'dev.boriken.canoa/client';

/// Where `initialize` names the control link whose unlocked routes this session reaches the network by: the number `routes/unlock`
/// and `routes/list` answer with. The host holds a route's unlock for the verified key and that link alone.
const linkMeta = 'dev.boriken.canoa/link';

/// A harness's name by its AOS harness id: the loaded agent's program, else the id as written.
String harnessLabel(String harness) => providerCatalog.byAos(harness)?.program ?? harness;

/// What became of one part of a profile.
enum ItemState {
  applied('applied'),
  unsupported('not supported'),
  off('off'),
  refused('refused');

  const ItemState(this.label);
  final String label;
}

/// One part of a profile ([key] such as `context`, `skills.review`, `mcp.github`, `env.TOKEN`, `model`), its [layer],
/// what became of it, and [how]: the channel it went through, or why it did not.
final class ProfileItem {
  const ProfileItem(this.key, this.layer, this.state, this.how, {this.offer});
  final String key, layer, how;
  final ItemState state;

  /// The Store runtime (a provider id such as `python_store`) that installs the program this part needs and the host lacks.
  final String? offer;

  @override
  String toString() => '$key ($layer): ${state.label}, $how';
}

/// What a session was given of its profile, for the harness it went to.
final class ProfileReport {
  const ProfileReport(this.harness, this.items, {this.loadout});

  /// The harness's name, or the agent entry's when Canoa does not know it.
  final String harness;
  final List<ProfileItem> items;

  /// The loadout the session started with, as the host resolved it (the one it was asked for, its profile's, its client kind's or
  /// the default); null when none applied and the session started with everything the profile holds.
  final String? loadout;

  Iterable<ProfileItem> get applied => items.where((item) => item.state == ItemState.applied);
  Iterable<ProfileItem> get notApplied => items.where((item) => item.state != ItemState.applied);

  /// One line for the conversation: how many applied, and which did not, by key.
  String get summary {
    // Each line names the overlay it comes from, so two overlays that miss the same thing are two lines.
    final missed = {
      for (final item in notApplied)
        item.layer.startsWith('overlay:')
            ? '${item.layer.substring('overlay:'.length)}: ${item.key} (${item.state.label})'
            : '${item.key} (${item.state.label})',
    };
    return 'Profile for ${harnessLabel(harness)}${loadout == null ? '' : ' (loadout $loadout)'}: ${applied.length} applied'
        '${missed.isEmpty ? '' : '; not applied: ${missed.join(', ')}'}';
  }
}

/// The host's report [meta] (an answer's `_meta[hostProfileMeta]`), or null when there is none or it is not one. [fallback] names
/// the harness when the host names none. The values of `model`, `effort` and `mode` are kept apart in [HostProfile.values].
HostProfile? hostProfileOf(Object? meta, {required String fallback}) {
  if (meta is! Map) return null;
  final items = meta['items'];
  if (items is! List) return null;
  final parsed = <ProfileItem>[];
  final values = <String, String>{};
  for (final each in items.take(512)) {
    if (each is! Map) continue;
    final key = each['key'], layer = each['layer'], state = each['state'], how = each['how'];
    if (key is! String || layer is! String || state is! String || how is! String) continue;
    final known = ItemState.values.where((candidate) => candidate.label == state).firstOrNull ?? ItemState.refused;
    parsed.add(ProfileItem(key, layer, known, how, offer: each['offer'] is String ? each['offer'] as String : null));
    if (each['value'] case final String value when const {'model', 'effort', 'mode'}.contains(key)) values[key] = value;
  }
  final harness = meta['harness'], loadout = meta['loadout'];
  return HostProfile(
    ProfileReport(
      harness is String && harness.isNotEmpty ? harness : fallback,
      parsed,
      loadout: loadout is String && loadout.isNotEmpty ? loadout : null,
    ),
    values,
  );
}

/// What the host reported of a profile: the report, and what it asks of the session's options.
final class HostProfile {
  const HostProfile(this.report, this.values);
  final ProfileReport report;

  /// The profile's `model`, `effort` and `mode`, by key: the host cannot set them, so the session's options do.
  final Map<String, String> values;
}

/// Profile items as rows: what, its layer, what became of it, and how or why.
class ProfileItemsTable extends StatelessWidget {
  const ProfileItemsTable({super.key, required this.items});
  final List<ProfileItem> items;

  @override
  Widget build(BuildContext context) {
    if (items.isEmpty) return const Text('Nothing else is set.');
    final scheme = Theme.of(context).colorScheme;
    return Table(
      columnWidths: const {
        0: IntrinsicColumnWidth(),
        1: IntrinsicColumnWidth(),
        2: IntrinsicColumnWidth(),
        3: FlexColumnWidth(),
      },
      children: [
        for (final item in items)
          TableRow(key: ValueKey('profile-item-${item.key}-${item.layer}'), children: [
            Padding(padding: const EdgeInsets.all(4), child: Text(showHidden(item.key))),
            Padding(padding: const EdgeInsets.all(4), child: Text(item.layer)),
            Padding(
              padding: const EdgeInsets.all(4),
              child: Text(item.state.label,
                  key: Key('profile-state-${item.key}'),
                  style: TextStyle(color: item.state == ItemState.applied ? null : scheme.error)),
            ),
            Padding(padding: const EdgeInsets.all(4), child: Text(showHidden(item.how))),
          ]),
      ],
    );
  }
}

/// What a session was given of its profile, from the conversation's header.
class ProfileReportDialog extends StatelessWidget {
  const ProfileReportDialog({super.key, required this.report});
  final ProfileReport report;

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: Text('Profile for ${harnessLabel(report.harness)}'),
    content: SizedBox(
      width: 640,
      child: SingleChildScrollView(
        child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          if (report.loadout case final loadout?) Padding(
            padding: const EdgeInsets.only(bottom: 8),
            child: Text('Loadout: $loadout', key: const Key('profile-loadout')),
          ),
          ProfileItemsTable(items: report.items),
        ]),
      ),
    ),
    actions: [TextButton(onPressed: () => Navigator.pop(context), child: const Text('Close'))],
  );
}
