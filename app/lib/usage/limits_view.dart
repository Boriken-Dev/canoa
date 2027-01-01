import 'package:material_ui/material_ui.dart';

import '../accounts/usage_view.dart';
import '../chat/session_picker.dart' show readAgo;
import '../l10n/app_text.dart';
import '../sources/source_icons.dart';
import 'usage_model.dart';

/// The allowances of each account the filters leave, under its provider: each bucket with how much is left, a bar, when it resets,
/// the pace and when it was read. An account several hosts reported is one card that says which hosts.
class LimitsView extends StatelessWidget {
  const LimitsView({
    super.key,
    required this.controller,
    required this.warnPermille,
  });

  final UsageController controller;
  final int warnPermille;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final text = Theme.of(context).textTheme;
    final small = text.bodySmall?.copyWith(color: scheme.onSurfaceVariant);
    final shown = controller.visible;
    final providers = {for (final each in shown) each.provider}.toList();
    final now = controller.clock;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (final MapEntry(:key, :value) in controller.problems.entries)
          Padding(
            padding: const EdgeInsets.only(bottom: 8),
            child: Text(
              context.t('usage.host_no_answer', {'host': controller.hostName(key), 'why': value}),
              key: Key('usage-problem $key'),
              style: small?.copyWith(color: scheme.error),
            ),
          ),
        if (shown.isEmpty && !(controller.linkLost && controller.all.isEmpty))
          Padding(
            padding: const EdgeInsets.symmetric(vertical: 24),
            child: Text(
              controller.loading
                  ? context.t('usage.asking')
                  : controller.all.isEmpty
                  ? context.t('usage.no_limits')
                  : context.t('usage.nothing_for_choice'),
              key: const Key('usage-limits-empty'),
              style: small,
            ),
          ),
        for (final provider in providers) ...[
          Padding(
            padding: const EdgeInsets.only(top: 8, bottom: 8),
            child: Row(children: [
              SourceMark.provider(provider, size: 20, key: Key('usage-provider-mark $provider')),
              const SizedBox(width: 8),
              Flexible(child: Text(controller.providerTitle(provider), key: Key('usage-provider $provider'), style: text.titleSmall)),
            ]),
          ),
          for (final each in shown.where((each) => each.provider == provider))
            Card(
              key: Key('usage-account ${each.id}'),
              margin: const EdgeInsets.only(bottom: 12),
              child: Padding(
                padding: const EdgeInsets.all(16),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Row(children: [
                      SourceMark.provider(each.provider, size: 22, key: Key('usage-account-mark ${each.id}')),
                      const SizedBox(width: 8),
                      Expanded(child: Text(each.unlisted ? context.t('usage.unlisted', {'id': each.name}) : each.name, style: text.titleMedium)),
                    ]),
                    if (each.loginNote case final why?)
                      Padding(
                        padding: const EdgeInsets.only(top: 2),
                        child: Text(context.t('usage.loginUnchecked', {'why': why}), key: Key('usage-login-note ${each.id}'), style: small),
                      ),
                    if (each.who case final who?)
                      Padding(
                        padding: const EdgeInsets.only(top: 2),
                        child: Text(who.text, key: Key('usage-who ${each.id}'), style: small),
                      ),
                    Padding(
                      padding: const EdgeInsets.only(top: 2, bottom: 12),
                      child: Text(
                        each.note != null
                            ? context.t(_noteHeading(each.note!.kind))
                            : each.hosts.isEmpty && each.asking
                            ? context.t('usage.asking_provider')
                            : each.hosts.isEmpty
                            ? context.t('usage.not_reported_long')
                            : context.t('usage.reported_by', {'hosts': each.hosts.map(controller.hostName).join(', ')}),
                        key: Key('usage-hosts ${each.id}'),
                        style: small,
                      ),
                    ),
                    if (each.note != null)
                      Text(each.note!.text, key: Key('usage-note ${each.id}'), style: each.note!.kind == ReadNoteKind.failed ? small?.copyWith(color: scheme.error) : text.bodyMedium)
                    else if (each.hosts.isNotEmpty || !each.asking) ...[
                      if (each.readFailure case final why?)
                        Padding(
                          padding: const EdgeInsets.only(bottom: 8),
                          child: Text(
                            context.t('usage.readFailed', {'why': why}),
                            key: Key('usage-failed ${each.id}'),
                            style: small?.copyWith(color: scheme.error),
                          ),
                        ),
                      AccountUsageView(
                        report: each.report,
                        now: now,
                        warnPermille: warnPermille,
                        large: true,
                        readAt: each.readAt,
                        spent: each.spent,
                      ),
                    ],
                    if (each.models case final models?) _Families(id: each.id, models: models),
                  ],
                ),
              ),
            ),
        ],
      ],
    );
  }
}

/// The model families an account offers, each with what is left of it: `unlimited` where the provider limits others and not
/// this one, `unknown` where nothing says.
class _Families extends StatelessWidget {
  const _Families({required this.id, required this.models});

  final String id;
  final AccountModels models;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final text = Theme.of(context).textTheme;
    final small = text.bodySmall?.copyWith(color: scheme.onSurfaceVariant);
    if (models.families.isEmpty && models.unknownBecause == null) return const SizedBox.shrink();
    // A login in use, or one only a chat reads, is said plainly: nothing failed.
    final waiting = switch (models.notRead) {
      'in_use' => 'usage.families_in_use',
      'until_chat' => 'usage.families_until_chat',
      _ => null,
    };
    return Padding(
      key: Key('usage-families $id'),
      padding: const EdgeInsets.only(top: 8),
      child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        Text(context.t('usage.families'), style: text.titleSmall),
        if (models.unknownBecause case final why?)
          Text(
            waiting == null ? context.t('usage.families_unknown', {'why': why}) : context.t('${waiting}_none'),
            key: Key('usage-families-unknown $id'),
            style: waiting == null ? small?.copyWith(color: scheme.error) : small,
          ),
        for (final family in models.families)
          Padding(
            padding: const EdgeInsets.only(top: 2),
            child: Row(children: [
              Expanded(child: Text(family.name, style: text.bodyMedium)),
              Text(
                switch (family.leftPermille) {
                  final left? => context.t('usage.family_left', {'percent': '${percentOf(left)}'}),
                  null => context.t(family.unlimited ? 'usage.family_unlimited' : 'usage.family_unknown'),
                },
                key: Key('usage-family $id ${family.name}'),
                style: text.bodyMedium?.copyWith(color: family.leftPermille == null ? scheme.onSurfaceVariant : null),
              ),
            ]),
          ),
        if (models.staleBecause case final why?)
          Padding(
            padding: const EdgeInsets.only(top: 4),
            child: Text(
              context.t(waiting ?? 'usage.families_stale', {'age': readAgo(context, models.ageSeconds ?? 0), 'why': why}),
              key: Key('usage-families-stale $id'),
              style: waiting == null ? small?.copyWith(color: scheme.tertiary) : small,
            ),
          ),
      ]),
    );
  }
}

String _noteHeading(ReadNoteKind kind) => switch (kind) {
  ReadNoteKind.notOffered => 'usage.not_offered',
  ReadNoteKind.notYet => 'usage.not_reported_yet',
  ReadNoteKind.failed => 'usage.could_not_read',
};
