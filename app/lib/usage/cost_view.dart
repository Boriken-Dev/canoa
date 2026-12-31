import 'package:material_ui/material_ui.dart';

import '../l10n/app_text.dart';
import 'spend_view.dart';
import 'usage_model.dart';

/// Millionths of a US dollar as dollars: `$1.50`, and four places under a cent so a small cost does not read as none.
String dollars(int microUsd) {
  final value = microUsd / 1e6;
  return microUsd > 0 && value < 0.01 ? '\$${value.toStringAsFixed(4)}' : '\$${value.toStringAsFixed(2)}';
}

/// The Usage section's Cost view: the cost the agents reported, summed. Canoa has no price table, so nothing here is an estimate.
class CostView extends StatelessWidget {
  const CostView({super.key, required this.controller});

  final UsageController controller;

  @override
  Widget build(BuildContext context) => SpendView(
    controller: controller,
    metric: SpendMetric(
      name: context.t('usage.view_cost'),
      columns: [
        MetricColumn(
          context.t('usage.reported_cost'),
          context.t('usage.reported_cost_help'),
          (row) => row.costMicroUsd,
          dollars,
        ),
      ],
      chart: (row) => row.costMicroUsd,
      chartFormat: (value) => dollars(value.round()),
      note: context.t('usage.cost_note'),
    ),
  );
}
