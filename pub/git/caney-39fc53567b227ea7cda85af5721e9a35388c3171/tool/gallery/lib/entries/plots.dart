import 'dart:math';
import 'dart:typed_data';

import 'package:caney/caney.dart';
import 'package:material_ui/material_ui.dart';

import '../entry.dart';

const plotEntries = [
  GalleryEntry(
    'grid',
    'Intensity grid',
    widgets: {'IntensityGrid'},
    builder: grid,
    size: Size(760, 340),
  ),
  GalleryEntry(
    'series',
    'Series',
    widgets: {'SeriesPlot'},
    builder: series,
    size: Size(760, 280),
  ),
  GalleryEntry(
    'band',
    'Band',
    widgets: {'SeriesPlot'},
    builder: band,
    size: Size(760, 280),
  ),
  GalleryEntry(
    'bars',
    'Bars',
    widgets: {'BarPlot'},
    builder: bars,
    size: Size(640, 280),
  ),
  GalleryEntry(
    'plot_words',
    'Words of a plot',
    widgets: {'PlotWordsScope'},
    builder: plotWords,
    size: Size(560, 240),
  ),
];

//> grid
Widget grid(BuildContext context) => IntensityGrid(
  label: 'Spectrogram',
  values: _levels,
  rows: 64,
  columns: 240,
  rowAxis: PlotAxis(
    first: 8000,
    last: 0,
    format: (hertz) => '${(hertz / 1000).toStringAsFixed(1)} kHz',
  ),
  columnAxis: PlotAxis(
    first: 0,
    last: 12,
    format: (seconds) => '${seconds.toStringAsFixed(1)} s',
  ),
  valueAxis: PlotAxis(format: (level) => '${level.round()} dB'),
);

final _noise = Random(1);
final _levels = Float32List.fromList([
  for (var row = 0; row < 64; row++)
    for (var column = 0; column < 240; column++)
      -70 +
          30 * exp(-pow((row - 32 - 18 * sin(column / 26)) / 4, 2)) +
          18 * exp(-pow((row - 50) / 2.5, 2)) * (column % 40 < 24 ? 1 : 0) +
          4 * _noise.nextDouble(),
]);
//<

//> series
Widget series(BuildContext context) => Held<PlotRange>(
  () => (start: 540, end: 900),
  builder: (context, range, set) => SeriesPlot(
    label: 'Temperature',
    values: _degrees,
    area: true,
    axis: PlotAxis(
      format: (minute) =>
          '${minute ~/ 60}:${(minute.round() % 60).toString().padLeft(2, '0')}',
      ticks: (from, to, most) => [
        for (var hour = 0; hour <= 24; hour += most > 8 ? 3 : 6)
          PlotTick(hour * 60, '$hour:00'),
      ],
    ),
    valueAxis: PlotAxis(format: (degrees) => '${degrees.round()} °C'),
    range: range,
    onRangeChanged: set,
  ),
);

final _degrees = Float32List.fromList([
  for (var minute = 0; minute < 1440; minute++)
    12 + 6 * sin((minute - 500) / 229) + sin(minute / 17) * 0.6,
]);
//<

//> band
Widget band(BuildContext context) => SeriesPlot.band(
  label: 'Recording',
  low: _low,
  high: _high,
  axis: PlotAxis(
    first: 0,
    last: 2,
    format: (seconds) => '${seconds.toStringAsFixed(1)} s',
  ),
  valueAxis: PlotAxis(format: (sample) => sample.toStringAsFixed(2)),
);

// A quiet stretch in the middle is where the two edges meet, and the line is still there.
double _envelope(int i, int sign) {
  final quiet = i >= 200 && i < 280;
  final reach = 0.05 + 0.62 * sin(i / 24).abs() + 0.08 * sin(i / 9).abs();
  return sign * (quiet ? 0.012 : reach);
}

final _low = Float32List.fromList([
  for (var i = 0; i < 480; i++) _envelope(i, -1),
]);
final _high = Float32List.fromList([
  for (var i = 0; i < 480; i++) _envelope(i, 1),
]);
//<

//> bars
// NaN is a month with no count, which is not a month of none.
Widget bars(BuildContext context) => BarPlot(
  label: 'Shelves made',
  labels: const ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun'],
  series: const [
    BarSeries(name: 'Oak', values: [12, 18, 9, 0, 14, 21]),
    BarSeries(name: 'Pine', values: [7, 4, double.nan, 11, 16, 8]),
  ],
  valueAxis: PlotAxis(format: (count) => '${count.round()}'),
  stacked: true,
);
//<

//> plot_words
Widget plotWords(BuildContext context) => PlotWordsScope(
  words: const PlotWords(), // extend it to say them in another language
  child: SeriesPlot(
    label: 'Load',
    values: const [2, 3, 5, 4, 8, 9, 7, 6, 3, 4, 2, 1],
    axis: PlotAxis(format: (month) => '${month.round() + 1}'),
    valueAxis: PlotAxis(format: (load) => '${load.round()}'),
  ),
);

//<
