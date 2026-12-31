import 'package:material_ui/material_ui.dart';

import '../l10n/app_text.dart';
import 'spend_view.dart';
import 'usage_model.dart';

/// The tokens each view counts, each with what it means.
List<MetricColumn> tokenColumns(BuildContext context) => [
  MetricColumn(context.t('usage.input'), context.t('usage.input_help'), (row) => row.input, groupDigits),
  MetricColumn(context.t('usage.cache_read'), context.t('usage.cache_read_help'), (row) => row.cacheRead, groupDigits),
  MetricColumn(context.t('usage.cache_write'), context.t('usage.cache_write_help'), (row) => row.cacheWrite, groupDigits),
  MetricColumn(context.t('usage.output'), context.t('usage.output_help'), (row) => row.output, groupDigits),
];

/// A count as the chart's axis says it: 1.2k, 3.4M.
String compactTokens(double value) {
  if (value >= 1e9) return '${(value / 1e9).toStringAsFixed(1)}B';
  if (value >= 1e6) return '${(value / 1e6).toStringAsFixed(1)}M';
  if (value >= 1e3) return '${(value / 1e3).toStringAsFixed(1)}k';
  return value.round().toString();
}

/// The Usage section's Tokens view: the four token counters the agents reported, over a range.
class TokensView extends StatelessWidget {
  const TokensView({super.key, required this.controller});

  final UsageController controller;

  @override
  Widget build(BuildContext context) => SpendView(
    controller: controller,
    metric: SpendMetric(
      name: context.t('usage.view_tokens'),
      columns: tokenColumns(context),
      chart: (row) => row.tokens,
      chartFormat: compactTokens,
      note: context.t('usage.tokens_note'),
    ),
  );
}
