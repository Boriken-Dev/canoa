import 'package:caney_core/caney_core.dart';
import 'package:caney_core/measures.dart';
import 'package:caney_core/src/measure_words.dart';
import 'package:test/test.dart';

final _now = DateTime(2026, 3, 10, 15);

final _en = AppWords('en');
final _es = AppWords('es');

String _ago(AppWords words, Duration before) =>
    words.ago(_now.subtract(before), now: _now);

void main() {
  test(
    'a clock is hours, minutes and seconds, the hours only where there are',
    () {
      expect(clockText(Duration.zero), '0:00');
      expect(clockText(const Duration(seconds: 7)), '0:07');
      expect(clockText(const Duration(seconds: 62)), '1:02');
      expect(
        clockText(const Duration(hours: 1, minutes: 2, seconds: 3)),
        '1:02:03',
      );
      expect(clockText(const Duration(hours: 26)), '26:00:00');
      expect(clockText(const Duration(seconds: -62)), '-1:02');
      expect(clockText(const Duration(milliseconds: 999)), '0:00');
      expect(clockText(const Duration(milliseconds: -500)), '0:00');
    },
  );

  group('a span', () {
    test('is its two largest units, none of them rounded up', () {
      expect(_en.span(Duration.zero), '0 s');
      expect(_en.span(const Duration(seconds: 45, milliseconds: 900)), '45 s');
      expect(_en.span(const Duration(minutes: 12, seconds: 30)), '12 min 30 s');
      expect(_en.span(const Duration(minutes: 80, seconds: 59)), '1 h 20 min');
      expect(_en.span(const Duration(hours: 1, seconds: 5)), '1 h');
      expect(_en.span(const Duration(hours: 27)), '1 day 3 h');
      expect(_en.span(const Duration(days: 3, minutes: 5)), '3 days');
      expect(_en.span(const Duration(seconds: -4)), '0 s');
    });

    test('has as many units as are asked for', () {
      const time = Duration(days: 1, hours: 2, minutes: 3, seconds: 4);
      expect(_en.span(time, units: 1), '1 day');
      expect(_en.span(time, units: 4), '1 day 2 h 3 min 4 s');
      expect(() => _en.span(time, units: 0), throwsArgumentError);
    });

    test('is said in Spanish', () {
      expect(_es.span(const Duration(minutes: 80)), '1 h 20 min');
      expect(_es.span(const Duration(days: 1)), '1 día');
      expect(_es.span(const Duration(days: 4)), '4 días');
    });

    test('goes no higher than the largest unit asked for', () {
      const time = Duration(days: 1, hours: 6, minutes: 3, seconds: 4);
      String said(SpanUnit largest, [int units = 2]) =>
          _en.span(time, largest: largest, units: units);
      expect(said(SpanUnit.days), '1 day 6 h');
      expect(said(SpanUnit.hours), '30 h 3 min');
      expect(said(SpanUnit.hours, 1), '30 h');
      expect(said(SpanUnit.minutes), '1803 min 4 s');
      expect(said(SpanUnit.seconds), '108184 s');
      expect(
        _en.span(const Duration(hours: 30), largest: SpanUnit.hours),
        '30 h',
      );
      expect(
        _en.span(const Duration(seconds: 5), largest: SpanUnit.hours),
        '5 s',
      );
      expect(_en.span(Duration.zero, largest: SpanUnit.hours), '0 s');
      expect(_en.span(Duration.zero, largest: SpanUnit.seconds), '0 s');
    });
  });

  group('a bit rate', () {
    test('is in thousands of bits, one decimal under a hundred', () {
      expect(_en.bitRate(0), '0 bit/s');
      expect(_en.bitRate(-0.4), '0 bit/s');
      expect(_en.bitRate(800), '800 bit/s');
      expect(_en.bitRate(999.6), '1 kbit/s');
      expect(_en.bitRate(128000), '128 kbit/s');
      expect(_en.bitRate(999960), '1 Mbit/s');
      expect(_en.bitRate(4200000), '4.2 Mbit/s');
      expect(_en.bitRate(2.5e9), '2.5 Gbit/s');
      expect(_en.bitRate(3e12), '3 Tbit/s');
    });

    test('has the decimal mark of who reads', () {
      expect(_es.bitRate(4200000), '4,2 Mbit/s');
      expect(AppWords('es-PR').bitRate(4200000), '4.2 Mbit/s');
    });

    test('of no number is refused', () {
      for (final number in [double.nan, double.infinity, -double.infinity]) {
        expect(() => _en.bitRate(number), throwsArgumentError);
      }
    });

    test('takes the app\'s word for a unit', () {
      const app = WordPack(
        strings: {
          'en': {'measure.Mbps': '{n} Mbps'},
        },
      );
      expect(AppWords('en', app: app).bitRate(4200000), '4.2 Mbps');
    });
  });

  group('an age', () {
    test('is just now, then one unit, floored', () {
      expect(_ago(_en, const Duration(seconds: 59)), 'just now');
      expect(_ago(_en, const Duration(minutes: 3, seconds: 59)), '3 min ago');
      expect(_ago(_en, const Duration(minutes: 119)), '1 h ago');
      expect(_ago(_en, const Duration(hours: 23)), '23 h ago');
      expect(_ago(_en, const Duration(hours: 30)), '1 day ago');
      expect(_ago(_en, const Duration(days: 40)), '40 days ago');
    });

    test('ahead of now says so', () {
      expect(_ago(_en, const Duration(seconds: -10)), 'in a moment');
      expect(_ago(_en, const Duration(minutes: -5)), 'in 5 min');
      expect(_ago(_es, const Duration(minutes: -5)), 'dentro de 5 min');
      expect(_ago(_es, const Duration(seconds: -10)), 'en un momento');
    });

    test('is just now for as long as asked', () {
      final then = _now.subtract(const Duration(seconds: 12));
      expect(
        _en.ago(then, now: _now, justNow: const Duration(seconds: 5)),
        '12 s ago',
      );
      expect(_en.ago(then, now: _now), 'just now');
    });

    test('is said in Spanish', () {
      expect(_ago(_es, Duration.zero), 'ahora mismo');
      expect(_ago(_es, const Duration(minutes: 3)), 'hace 3 min');
      expect(_ago(_es, const Duration(days: 4)), 'hace 4 días');
    });

    test('is the same whatever zone each time is written in', () {
      final then = _now.subtract(const Duration(hours: 2)).toUtc();
      expect(_en.ago(then, now: _now), '2 h ago');
    });
  });

  group('a day and a time', () {
    test('is named by its day from now, on the calendar of now', () {
      expect(
        _en.dayTime(DateTime(2026, 3, 10, 0, 5), now: _now),
        'today at 00:05',
      );
      expect(
        _en.dayTime(DateTime(2026, 3, 11, 9, 5), now: _now),
        'tomorrow at 09:05',
      );
      expect(
        _en.dayTime(DateTime(2026, 3, 9, 23, 59), now: _now),
        'yesterday at 23:59',
      );
      expect(
        _en.dayTime(DateTime(2026, 3, 1, 12, 2), now: _now),
        '2026-03-01 at 12:02',
      );
      expect(
        _es.dayTime(DateTime(2026, 3, 11, 1, 5), now: _now),
        'mañana, 01:05',
      );
    });

    test('is counted in UTC where now is', () {
      final now = DateTime.utc(2026, 3, 10, 1);
      expect(
        _en.dayTime(DateTime.utc(2026, 3, 9, 23), now: now),
        'yesterday at 23:00',
      );
    });
  });

  group('a size', () {
    test('is in units of 1024, one decimal under a hundred', () {
      expect(_en.byteSize(0), '0 bytes');
      expect(_en.byteSize(1), '1 byte');
      expect(_en.byteSize(1023), '1023 bytes');
      expect(_en.byteSize(1024), '1 KiB');
      expect(_en.byteSize(4404019), '4.2 MiB');
      expect(_en.byteSize(445644800), '425 MiB');
      expect(_en.byteSize(3 * 1024 * 1024 * 1024), '3 GiB');
      expect(_en.byteSize(-2048), '-2 KiB');
    });

    test('that rounds to the next unit is in it', () {
      expect(_en.byteSize(1048535), '1 MiB');
      expect(_en.byteSize(999999, thousands: true), '1 MB');
    });

    test('is in thousands where asked', () {
      expect(_en.byteSize(999, thousands: true), '999 bytes');
      expect(_en.byteSize(1000, thousands: true), '1 kB');
      expect(_en.byteSize(4200000, thousands: true), '4.2 MB');
      expect(
        _en.byteSize(5 * 1000 * 1000 * 1000 * 1000, thousands: true),
        '5 TB',
      );
    });

    test('has the decimal mark of who reads', () {
      expect(_es.byteSize(4404019), '4,2 MiB');
      expect(AppWords('es-ES').byteSize(4404019), '4,2 MiB');
      expect(AppWords('es-PR').byteSize(4404019), '4.2 MiB');
      expect(AppWords('es-MX').byteSize(4404019), '4.2 MiB');
      expect(AppWords('tlh').byteSize(4404019), '4.2 MiB');
    });
  });

  group('a count', () {
    test('is a few characters', () {
      expect(_en.compactCount(0), '0');
      expect(_en.compactCount(950), '950');
      expect(_en.compactCount(1500), '1.5k');
      expect(_en.compactCount(120000), '120k');
      expect(_en.compactCount(999999), '1M');
      expect(_en.compactCount(2400000), '2.4M');
      expect(_en.compactCount(1200000000), '1.2B');
      expect(_en.compactCount(3000000000000), '3T');
      expect(_en.compactCount(-1500), '-1.5k');
    });

    test('of less than half of one is none, and of no number is refused', () {
      expect(_en.compactCount(-0.4), '0');
      expect(_en.compactCount(-0.0), '0');
      for (final number in [double.nan, double.infinity, -double.infinity]) {
        expect(() => _en.compactCount(number), throwsArgumentError);
      }
    });

    test('is said in Spanish', () {
      expect(_es.compactCount(120000), '120 mil');
      expect(_es.compactCount(2400000), '2,4 M');
      expect(_es.compactCount(1200000000), '1,2 mil M');
    });
  });

  group('the app\'s words come first', () {
    const app = WordPack(
      strings: {
        'en': {
          'measure.ago': '{time} back',
          'measure.minutes.one': '{count} minute',
          'measure.minutes.other': '{count} minutes',
          'measure.KiB': '{n} K',
        },
        'es': {'measure.justNow': 'ya'},
      },
    );

    test('over caney\'s, key by key', () {
      final words = AppWords('en', app: app);
      expect(_ago(words, const Duration(minutes: 3)), '3 minutes back');
      expect(_ago(words, const Duration(minutes: 1)), '1 minute back');
      expect(_ago(words, const Duration(hours: 3)), '3 h back');
      expect(words.byteSize(2048), '2 K');
      expect(_ago(AppWords('es', app: app), Duration.zero), 'ya');
    });

    test('and over the words of a library under the app', () {
      const base = WordPack(
        strings: {
          'en': {'measure.justNow': 'this moment', 'measure.soon': 'shortly'},
        },
      );
      final words = AppWords(
        'en',
        app: const WordPack(
          strings: {
            'en': {'measure.justNow': 'now'},
          },
        ),
        base: base,
      );
      expect(_ago(words, Duration.zero), 'now');
      expect(_ago(words, const Duration(seconds: -3)), 'shortly');
    });
  });

  test('Spanish has every key English has', () {
    final strings = measureWords.tables;
    expect(strings['es']!.keys.toSet(), strings['en']!.keys.toSet());
  });
}
