import 'package:caney_core/links.dart';
import 'package:test/test.dart';

DateTime _at(int milliseconds) =>
    DateTime.fromMillisecondsSinceEpoch(milliseconds, isUtc: true);

void main() {
  group('PlayerLink', () {
    test('const constructor and value equality', () {
      final a = PlayerLink(
        lag: const Duration(milliseconds: 80),
        bitsPerSecond: 4e6,
        measured: _at(1000),
      );
      final b = PlayerLink(
        lag: const Duration(milliseconds: 80),
        bitsPerSecond: 4e6,
        measured: _at(1000),
      );
      final differentLag = PlayerLink(
        lag: null,
        bitsPerSecond: 4e6,
        measured: _at(1000),
      );
      final differentSpeed = PlayerLink(
        lag: const Duration(milliseconds: 80),
        bitsPerSecond: 5e6,
        measured: _at(1000),
      );
      final differentTime = PlayerLink(
        lag: const Duration(milliseconds: 80),
        bitsPerSecond: 4e6,
        measured: _at(2000),
      );

      expect(a, equals(b));
      expect(a.hashCode, equals(b.hashCode));
      expect(a, isNot(equals(differentLag)));
      expect(a, isNot(equals(differentSpeed)));
      expect(a, isNot(equals(differentTime)));
    });
  });

  group('LinkMeasure', () {
    test('starts null with no begin and answers with written-out numbers', () {
      final measure = LinkMeasure();
      expect(measure.link, isNull);

      // 100,000 bytes = 800,000 bits in 400 ms -> 2,000,000 bit/s; lag = 100 ms.
      measure.piece(
        asked: _at(0),
        firstByte: _at(100),
        lastByte: _at(500),
        bytes: 100000,
      );

      final link = measure.link!;
      expect(link.lag, const Duration(milliseconds: 100));
      expect(link.bitsPerSecond, closeTo(2e6, 1e-6));
      expect(link.measured, _at(500));
    });

    test('two overlapping pieces share one union stretch', () {
      final measure = LinkMeasure();
      // Picture: 500,000 bytes (4,000,000 bits) from 1000 ms to 2000 ms (wait 100 ms).
      // Sound:   100,000 bytes (  800,000 bits) from 1000 ms to 1500 ms (wait 120 ms).
      // Union stretch is [1000, 2000] = 1000 ms, total = 4,800,000 bits -> 4,800,000 bit/s.
      measure.piece(
        asked: _at(900),
        firstByte: _at(1000),
        lastByte: _at(2000),
        bytes: 500000,
      );
      measure.piece(
        asked: _at(880),
        firstByte: _at(1000),
        lastByte: _at(1500),
        bytes: 100000,
      );

      final link = measure.link!;
      expect(link.bitsPerSecond, closeTo(4.8e6, 1e-6));
      expect(link.lag, const Duration(milliseconds: 110));
      expect(link.measured, _at(2000));
    });

    test('partially overlapping and disjoint stretches', () {
      final measure = LinkMeasure();
      // Piece 1: 100,000 bytes over [1000, 2000]
      // Piece 2: 100,000 bytes over [1500, 2500]  -> union [1000, 2500] = 1500 ms
      // Piece 3: 100,000 bytes over [5000, 5500]  -> disjoint, +500 ms = 2000 ms total
      // Total: 300,000 bytes = 2,400,000 bits over 2.0 s -> 1,200,000 bit/s.
      measure.piece(
        asked: _at(950),
        firstByte: _at(1000),
        lastByte: _at(2000),
        bytes: 100000,
      );
      measure.piece(
        asked: _at(1430),
        firstByte: _at(1500),
        lastByte: _at(2500),
        bytes: 100000,
      );
      measure.piece(
        asked: _at(4910),
        firstByte: _at(5000),
        lastByte: _at(5500),
        bytes: 100000,
      );

      final link = measure.link!;
      expect(link.bitsPerSecond, closeTo(1.2e6, 1e-6));
      // Waits: 50, 70, 90 ms -> median 70 ms.
      expect(link.lag, const Duration(milliseconds: 70));
      expect(link.measured, _at(5500));
    });

    test('a link that gets slower is seen within some pieces', () {
      final measure = LinkMeasure();
      var t = 0;
      // 8 fast pieces: 10 Mbps (500,000 bytes in 400 ms), lag 40 ms.
      for (var i = 0; i < 8; i++) {
        measure.piece(
          asked: _at(t),
          firstByte: _at(t + 40),
          lastByte: _at(t + 440),
          bytes: 500000,
        );
        t += 1000;
      }
      expect(measure.link!.bitsPerSecond, closeTo(10e6, 1e-3));
      expect(measure.link!.lag, const Duration(milliseconds: 40));

      // One odd slow piece does not turn the measurement on its own.
      measure.piece(
        asked: _at(t),
        firstByte: _at(t + 400),
        lastByte: _at(t + 2400),
        bytes: 500000,
      );
      t += 3000;
      expect(measure.link!.lag, const Duration(milliseconds: 40));
      expect(measure.link!.bitsPerSecond, greaterThan(5e6));

      // Link stays slow at 2 Mbps (500,000 bytes in 2000 ms), lag 250 ms.
      for (var i = 0; i < 7; i++) {
        measure.piece(
          asked: _at(t),
          firstByte: _at(t + 250),
          lastByte: _at(t + 2250),
          bytes: 500000,
        );
        t += 3000;
      }
      expect(measure.link!.bitsPerSecond, closeTo(2e6, 1e-3));
      expect(measure.link!.lag, const Duration(milliseconds: 250));
    });

    test('pieces whose stretch is too short count for no speed', () {
      final measure = LinkMeasure();
      // 5 ms stretch (cached / single packet): must not count for speed.
      measure.piece(
        asked: _at(0),
        firstByte: _at(50),
        lastByte: _at(55),
        bytes: 200000,
      );
      expect(measure.link, isNull);

      // 19 ms stretch: still below the 20 ms bound.
      measure.piece(
        asked: _at(100),
        firstByte: _at(150),
        lastByte: _at(169),
        bytes: 200000,
      );
      expect(measure.link, isNull);

      // Real piece: 200,000 bytes in 400 ms -> 4 Mbps.
      measure.piece(
        asked: _at(200),
        firstByte: _at(250),
        lastByte: _at(650),
        bytes: 200000,
      );
      expect(measure.link!.bitsPerSecond, closeTo(4e6, 1e-6));

      // Another 2 ms cached piece must not inflate speed.
      measure.piece(
        asked: _at(700),
        firstByte: _at(701),
        lastByte: _at(703),
        bytes: 500000,
      );
      expect(measure.link!.bitsPerSecond, closeTo(4e6, 1e-6));

      // Exactly 20 ms counts for speed: 5,000 bytes in 20 ms -> 2 Mbps.
      final exact = LinkMeasure()
        ..piece(
          asked: _at(0),
          firstByte: _at(10),
          lastByte: _at(30),
          bytes: 5000,
        );
      expect(exact.link!.bitsPerSecond, closeTo(2e6, 1e-6));
    });

    test('pieces here in under 20 ms, as from a cache, count for no lag', () {
      final measure = LinkMeasure()
        ..piece(
          asked: _at(0),
          firstByte: _at(80),
          lastByte: _at(480),
          bytes: 200000,
        );
      for (var i = 0; i < 5; i++) {
        final t = 1000 + i * 100;
        measure.piece(
          asked: _at(t),
          firstByte: _at(t + 1),
          lastByte: _at(t + 4),
          bytes: 200000,
        );
      }
      expect(measure.link!.lag, const Duration(milliseconds: 80));
    });

    test('measured is the time of the speed, not of a later lag', () {
      final measure = LinkMeasure()
        ..piece(
          asked: _at(0),
          firstByte: _at(80),
          lastByte: _at(480),
          bytes: 200000,
        )
        // The link has become too fast to time: only its lag is new.
        ..piece(
          asked: _at(9000),
          firstByte: _at(9060),
          lastByte: _at(9070),
          bytes: 200000,
        );
      expect(measure.link!.lag, const Duration(milliseconds: 70));
      expect(measure.link!.bitsPerSecond, closeTo(4e6, 1e-6));
      expect(measure.link!.measured, _at(480));
    });

    test('serverWaited pieces count for speed but not lag', () {
      final measure = LinkMeasure();
      // Server waited 2 seconds to encode, then sent 250,000 bytes in 500 ms -> 4 Mbps.
      measure.piece(
        asked: _at(0),
        firstByte: _at(2000),
        lastByte: _at(2500),
        bytes: 250000,
        serverWaited: true,
      );
      expect(measure.link!.lag, isNull);
      expect(measure.link!.bitsPerSecond, closeTo(4e6, 1e-6));
      expect(measure.link!.measured, _at(2500));

      // A piece without serverWaited gives lag without including the 2 s wait.
      measure.piece(
        asked: _at(3000),
        firstByte: _at(3060),
        lastByte: _at(3560),
        bytes: 250000,
      );
      expect(measure.link!.lag, const Duration(milliseconds: 60));
    });

    test('begin answers until measured and is soon outweighed', () {
      final initial = PlayerLink(
        lag: const Duration(milliseconds: 90),
        bitsPerSecond: 10e6,
        measured: _at(100),
      );
      final measure = LinkMeasure(begin: initial);
      expect(measure.link, initial);

      // A serverWaited piece keeps begin's lag until a non-serverWaited piece arrives.
      measure.piece(
        asked: _at(1000),
        firstByte: _at(2500),
        lastByte: _at(3000),
        bytes: 125000, // 2 Mbps
        serverWaited: true,
      );
      expect(measure.link!.lag, const Duration(milliseconds: 90));
      expect(measure.link!.measured, _at(3000));
      // Blended between 10 Mbps and 2 Mbps on the first piece.
      expect(measure.link!.bitsPerSecond, greaterThan(2e6));
      expect(measure.link!.bitsPerSecond, lessThan(10e6));

      // First non-serverWaited piece replaces begin's lag.
      measure.piece(
        asked: _at(4000),
        firstByte: _at(4040),
        lastByte: _at(4540),
        bytes: 125000, // 2 Mbps
      );
      expect(measure.link!.lag, const Duration(milliseconds: 40));

      // After a full window of 2 Mbps pieces, begin is completely outweighed.
      for (var i = 0; i < 6; i++) {
        final t = 5000 + i * 1000;
        measure.piece(
          asked: _at(t),
          firstByte: _at(t + 40),
          lastByte: _at(t + 540),
          bytes: 125000,
        );
      }
      expect(measure.link!.bitsPerSecond, closeTo(2e6, 1e-3));
    });

    test('pieces told late and out of order keep newest by lastByte', () {
      final measure = LinkMeasure();
      // Tell 8 recent pieces at 4 Mbps, lag 50 ms (t = 10s..17s).
      for (var i = 0; i < 8; i++) {
        final t = 10000 + i * 1000;
        measure.piece(
          asked: _at(t),
          firstByte: _at(t + 50),
          lastByte: _at(t + 550),
          bytes: 250000,
        );
      }
      expect(measure.link!.bitsPerSecond, closeTo(4e6, 1e-3));
      expect(measure.link!.measured, _at(17550));

      // A very late old piece from t = 1s must not displace the newer window or move measured back.
      measure.piece(
        asked: _at(1000),
        firstByte: _at(1500),
        lastByte: _at(3500),
        bytes: 50000, // 200 kbps, 500 ms lag
      );
      expect(measure.link!.bitsPerSecond, closeTo(4e6, 1e-3));
      expect(measure.link!.lag, const Duration(milliseconds: 50));
      expect(measure.link!.measured, _at(17550));

      // Out-of-order pieces within the window produce the same result regardless of order.
      final a = LinkMeasure();
      final b = LinkMeasure();
      final pieces = [
        (asked: 1000, first: 1050, last: 1550, bytes: 250000),
        (asked: 2000, first: 2080, last: 2580, bytes: 125000),
        (asked: 3000, first: 3020, last: 3520, bytes: 500000),
      ];
      for (final p in pieces) {
        a.piece(
          asked: _at(p.asked),
          firstByte: _at(p.first),
          lastByte: _at(p.last),
          bytes: p.bytes,
        );
      }
      for (final p in pieces.reversed) {
        b.piece(
          asked: _at(p.asked),
          firstByte: _at(p.first),
          lastByte: _at(p.last),
          bytes: p.bytes,
        );
      }
      expect(a.link, equals(b.link));
    });

    test('nonsense is left out and throws nothing', () {
      final measure = LinkMeasure();
      // Last byte before first byte.
      measure.piece(
        asked: _at(100),
        firstByte: _at(300),
        lastByte: _at(200),
        bytes: 100000,
      );
      // First byte before asked.
      measure.piece(
        asked: _at(300),
        firstByte: _at(200),
        lastByte: _at(600),
        bytes: 100000,
      );
      // Zero and negative bytes.
      measure.piece(
        asked: _at(0),
        firstByte: _at(100),
        lastByte: _at(500),
        bytes: 0,
      );
      measure.piece(
        asked: _at(0),
        firstByte: _at(100),
        lastByte: _at(500),
        bytes: -50,
      );
      expect(measure.link, isNull);
    });
  });

  group('pieceLength', () {
    PlayerLink link(double bitsPerSecond, Duration? lag) =>
        PlayerLink(lag: lag, bitsPerSecond: bitsPerSecond, measured: _at(1000));

    test('returns shortest whole-fragment length keeping up within share', () {
      // lag = 400 ms, bitrate = 2 Mbps, speed = 10 Mbps -> ratio = 0.2, margin = 0.6.
      // lag / margin = 400 / 0.6 = 666.67 ms -> shortest 500 ms fragment is 1000 ms.
      expect(
        pieceLength(
          link: link(10e6, const Duration(milliseconds: 400)),
          bitrate: 2e6,
          fragment: const Duration(milliseconds: 500),
          least: const Duration(milliseconds: 500),
          most: const Duration(seconds: 6),
        ),
        const PieceOf(Duration(seconds: 1)),
      );

      // Never under least, even when lag is tiny.
      expect(
        pieceLength(
          link: link(10e6, const Duration(milliseconds: 10)),
          bitrate: 2e6,
          fragment: const Duration(milliseconds: 500),
          least: const Duration(seconds: 2),
          most: const Duration(seconds: 6),
        ),
        const PieceOf(Duration(seconds: 2)),
      );

      // Exact boundary (share = 0.7, ratio = 0.1 -> margin = 0.6, lag = 600 ms -> L = 1000 ms).
      expect(
        pieceLength(
          link: link(10e6, const Duration(milliseconds: 600)),
          bitrate: 1e6,
          fragment: const Duration(seconds: 1),
          least: const Duration(seconds: 1),
          most: const Duration(seconds: 6),
          share: 0.7,
        ),
        const PieceOf(Duration(seconds: 1)),
      );
    });

    test('NoLengthKeepsUp when over most or speed cannot keep up', () {
      // Over most: lag = 2 s, ratio = 0.2, margin = 0.6 -> needs 3.33 s (4 s), most = 3 s.
      expect(
        pieceLength(
          link: link(10e6, const Duration(seconds: 2)),
          bitrate: 2e6,
          fragment: const Duration(seconds: 1),
          least: const Duration(seconds: 1),
          most: const Duration(seconds: 3),
        ),
        const NoLengthKeepsUp(),
      );

      // bitrate / speed == share -> NoLengthKeepsUp even with zero lag.
      expect(
        pieceLength(
          link: link(2.5e6, Duration.zero),
          bitrate: 2e6,
          fragment: const Duration(seconds: 1),
          least: const Duration(seconds: 1),
          most: const Duration(seconds: 10),
        ),
        const NoLengthKeepsUp(),
      );

      // bitrate / speed > share -> NoLengthKeepsUp.
      expect(
        pieceLength(
          link: link(2e6, const Duration(milliseconds: 10)),
          bitrate: 2e6,
          fragment: const Duration(seconds: 1),
          least: const Duration(seconds: 1),
          most: const Duration(seconds: 10),
        ),
        const NoLengthKeepsUp(),
      );
    });

    test('LagUnknown when lag is null, but NoLengthKeepsUp first on speed', () {
      expect(
        pieceLength(
          link: link(10e6, null),
          bitrate: 2e6,
          fragment: const Duration(seconds: 1),
          least: const Duration(seconds: 1),
          most: const Duration(seconds: 6),
        ),
        const LagUnknown(),
      );

      // Speed alone says no length keeps up -> NoLengthKeepsUp even with null lag.
      expect(
        pieceLength(
          link: link(2.5e6, null),
          bitrate: 2e6,
          fragment: const Duration(seconds: 1),
          least: const Duration(seconds: 1),
          most: const Duration(seconds: 6),
        ),
        const NoLengthKeepsUp(),
      );
    });

    test('inUse hysteresis, keeping-up check, and least/most bounds', () {
      // lag = 1500 ms, ratio = 0.2, margin = 0.6 -> newL = 3 s.
      // inUse = 2 s differs by 1 fragment (1 s) and 1.5 + 2*0.2 = 1.9 <= 2.0 (keeps up) -> keep 2 s.
      expect(
        pieceLength(
          link: link(10e6, const Duration(milliseconds: 1500)),
          bitrate: 2e6,
          fragment: const Duration(seconds: 1),
          least: const Duration(seconds: 1),
          most: const Duration(seconds: 10),
          inUse: const Duration(seconds: 2),
        ),
        const PieceOf(Duration(seconds: 2)),
      );

      // lag = 1700 ms -> newL = 3 s (still within 1 fragment of 2 s),
      // but 1.7 + 2*0.2 = 2.1 > 2.0 (no longer keeps up at all) -> switch to 3 s.
      expect(
        pieceLength(
          link: link(10e6, const Duration(milliseconds: 1700)),
          bitrate: 2e6,
          fragment: const Duration(seconds: 1),
          least: const Duration(seconds: 1),
          most: const Duration(seconds: 10),
          inUse: const Duration(seconds: 2),
        ),
        const PieceOf(Duration(seconds: 3)),
      );

      // Differs by more than one fragment (newL = 4 s, inUse = 2 s) -> switch to 4 s.
      expect(
        pieceLength(
          link: link(10e6, const Duration(milliseconds: 1900)),
          bitrate: 2e6,
          fragment: const Duration(seconds: 1),
          least: const Duration(seconds: 1),
          most: const Duration(seconds: 10),
          inUse: const Duration(seconds: 2),
        ),
        const PieceOf(Duration(seconds: 4)),
      );

      // inUse outside [least, most] is not kept even if within one fragment.
      expect(
        pieceLength(
          link: link(10e6, const Duration(milliseconds: 100)),
          bitrate: 2e6,
          fragment: const Duration(seconds: 1),
          least: const Duration(seconds: 2),
          most: const Duration(seconds: 4),
          inUse: const Duration(seconds: 1),
        ),
        const PieceOf(Duration(seconds: 2)),
      );
      expect(
        pieceLength(
          link: link(10e6, const Duration(milliseconds: 2000)),
          bitrate: 2e6,
          fragment: const Duration(seconds: 1),
          least: const Duration(seconds: 2),
          most: const Duration(seconds: 4),
          inUse: const Duration(seconds: 5),
        ),
        const PieceOf(Duration(seconds: 4)),
      );
    });

    test('wrong arguments throw ArgumentError', () {
      PieceLength call({
        PlayerLink? l,
        double bitrate = 2e6,
        Duration fragment = const Duration(seconds: 1),
        Duration least = const Duration(seconds: 1),
        Duration most = const Duration(seconds: 6),
        double share = 0.8,
        Duration? inUse,
      }) => pieceLength(
        link: l ?? link(10e6, const Duration(milliseconds: 100)),
        bitrate: bitrate,
        fragment: fragment,
        least: least,
        most: most,
        share: share,
        inUse: inUse,
      );

      expect(
        () => call(l: link(0, const Duration(milliseconds: 10))),
        throwsArgumentError,
      );
      expect(
        () => call(l: link(-1, const Duration(milliseconds: 10))),
        throwsArgumentError,
      );
      expect(
        () => call(l: link(double.nan, const Duration(milliseconds: 10))),
        throwsArgumentError,
      );
      expect(
        () => call(l: link(double.infinity, const Duration(milliseconds: 10))),
        throwsArgumentError,
      );
      expect(
        () => call(l: link(10e6, const Duration(milliseconds: -1))),
        throwsArgumentError,
      );
      expect(() => call(bitrate: 0), throwsArgumentError);
      expect(() => call(bitrate: -100), throwsArgumentError);
      expect(() => call(bitrate: double.nan), throwsArgumentError);
      expect(() => call(bitrate: double.infinity), throwsArgumentError);
      expect(() => call(fragment: Duration.zero), throwsArgumentError);
      expect(
        () => call(fragment: const Duration(milliseconds: -1)),
        throwsArgumentError,
      );
      expect(() => call(least: Duration.zero), throwsArgumentError);
      expect(
        () => call(
          least: const Duration(seconds: 4),
          most: const Duration(seconds: 3),
        ),
        throwsArgumentError,
      );
      expect(() => call(share: 0), throwsArgumentError);
      expect(() => call(share: -0.5), throwsArgumentError);
      expect(() => call(share: 1.1), throwsArgumentError);
      expect(() => call(share: double.nan), throwsArgumentError);
      expect(() => call(inUse: Duration.zero), throwsArgumentError);
      expect(
        () => call(inUse: const Duration(seconds: -1)),
        throwsArgumentError,
      );
    });
  });

  group('linkFromLoads', () {
    LoadTiming load(int asked, int first, int last, int bytes) => (
      asked: _at(asked),
      firstByte: _at(first),
      lastByte: _at(last),
      bytes: bytes,
    );
    PlayerLink? of(List<LoadTiming> loads) => linkFromLoads(loads);

    test(
      'files side by side share the link, and what came later is no part of it',
      () {
        // The page of an application over a line of 270 ms, as a browser timed it.
        final link = of([
          load(328, 603, 606, 1119),
          load(1216, 1557, 6531, 2971204),
          load(1216, 1488, 1759, 27891),
          load(1482, 1803, 4072, 1269361),
          load(4750, 5026, 6190, 279918),
          load(7662, 8137, 8943, 148565),
          load(10484, 11406, 12548, 640031),
        ])!;
        expect(link.lag, const Duration(milliseconds: 272));
        expect(link.bitsPerSecond, closeTo(4548374 * 8 / 5.043, 1));
        expect(link.measured, _at(6531));
      },
    );

    test('a near server is as fast as it was', () {
      final link = of([
        load(6, 10, 11, 1119),
        load(232, 315, 413, 2971204),
        load(260, 305, 495, 1269361),
      ])!;
      expect(link.lag, const Duration(milliseconds: 4));
      expect(link.bitsPerSecond, closeTo(4240565 * 8 / 0.190, 1));
    });

    test('too little to tell a link from a server gives nothing', () {
      expect(of([]), isNull);
      expect(of([load(0, 4, 1200, 999999)]), isNull);
      expect(of([load(0, 4, 1200, 1000000)]), isNotNull);
      // Files one after the other are not put together.
      expect(
        of([load(0, 4, 600, 600000), load(600, 700, 1300, 600000)]),
        isNull,
      );
      // A second visit: all of it asked about, none of it sent again.
      expect(
        of([
          for (var i = 0; i < 20; i++)
            load(i * 10, i * 10 + 4, i * 10 + 5, 300),
        ]),
        isNull,
      );
    });

    test('a fast link far away is not taken for a slow one', () {
      // 4 MB take a young connection eight round trips whatever the link carries.
      expect(of([load(0, 280, 2600, 4000000)]), isNull);
      expect(
        of([load(0, 280, 5000, 4000000)])!.bitsPerSecond,
        closeTo(4e6 * 8 / 4.72, 1),
      );
      // Near by the same time is the link's own.
      expect(of([load(0, 10, 2330, 4000000)]), isNotNull);
    });

    test('a load that something else holds back is not the link', () {
      final page = [
        load(6, 10, 11, 1119),
        load(232, 315, 413, 2971204),
        load(260, 305, 495, 1269361),
      ];
      final alone = of(page)!;
      expect(alone.bitsPerSecond, closeTo(4240565 * 8 / 0.190, 1));
      // Events told for ten minutes, and a film sent as it is watched.
      expect(of([...page, load(200, 210, 600210, 40000)]), alone);
      expect(of([...page, load(200, 210, 1200210, 750000000)]), alone);
      expect(
        of([
          load(200, 210, 1200210, 750000000),
          ...page,
          load(200, 210, 600210, 40000),
        ]),
        alone,
      );
    });

    test('what no browser times, and a cache, count for nothing', () {
      final good = load(0, 10, 1000, 2000000);
      expect(
        of([
          good,
          load(50, 20, 900, 5000000),
          load(0, 900, 800, 5000000),
          load(0, 0, 1, 0),
        ]),
        of([good]),
      );
      expect(of([load(0, 1, 10, 3000000)]), isNull);
    });
  });
}
