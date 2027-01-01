// The rule by which a live item in pieces begins, alone and over the appends of 23 cold starts of real channels in
// Chromium: pieces of 0.5 s, segments of 2 s, 1.5 s behind asked for. "near": a server on the same network; "far": one
// 65 ms away, over a link on which a piece takes some 0.3 s to cross.
import 'dart:math' as math;

import 'package:caney_player/src/live_start.dart';
import 'package:flutter_test/flutter_test.dart';

/// Of each start: its name, the ms behind now that its first data was, the ms after that data that the element began to
/// move, the times its picture then stood, and when the end of its buffer came where, as `ms after the first data:ms of
/// the item`.
const _recorded = <(String, int, int, int, String)>[
  (
    'near 1',
    404,
    125,
    1,
    '0:297 250:618 900:1118 1350:1619 1875:2119 2300:2620 2825:3120 3275:3621 3750:4121 4225:4622 '
        '4875:5122 5350:5623 5825:6123 6325:6624 6800:7124 7275:7625 7750:8125',
  ),
  (
    'near 2',
    547,
    116,
    0,
    '0:394 525:901 1000:1434 1525:1935 1976:2435 2450:2936 2925:3436 3600:3937 4050:4437 4550:4938 '
        '5000:5438 5500:5939 5975:6439 6450:6940 6950:7440 7600:7941',
  ),
  (
    'near 3',
    470,
    456,
    0,
    '0:175 353:684 825:1185 1327:1602 1350:1685 1475:1935 2126:2136 2150:2436 2600:2936 3075:3437 '
        '3550:3937 4075:4438 4525:4938 5000:5439 5475:5939 6125:6440 6575:6940 7075:7441 7551:7941',
  ),
  (
    'near 4',
    542,
    245,
    0,
    '0:2 125:514 600:1018 1100:1519 1551:1919 1581:2002 2075:2503 2525:3003 3025:3504 3500:4004 '
        '4150:4505 4600:5005 5100:5506 5575:6006 6050:6507 6525:7007 7000:7508 7475:8008',
  ),
  (
    'near 5',
    284,
    683,
    0,
    '0:166 562:667 700:884 1200:1385 1650:1885 2150:2386 2626:2886 3125:3387 3750:3887 4225:4388 '
        '4725:4888 5200:5389 5650:5889 6125:6390 6625:6890 7300:7391 7750:7891',
  ),
  (
    'near 6',
    488,
    141,
    0,
    '0:18 25:530 677:901 700:1034 1175:1535 1475:1968 2000:2469 2575:2969 3075:3470 3550:3970 '
        '4050:4471 4525:4971 5000:5472 5475:5972 6150:6473 6600:6973 7075:7474 7550:7974',
  ),
  (
    'near 7',
    474,
    397,
    0,
    '0:114 300:618 800:1118 1276:1619 1575:1952 2076:1970 2100:2453 2550:2953 3051:3454 3502:3804 '
        '3525:3954 4175:4455 4625:4955 5101:5456 5600:5956 6100:6457 6550:6957 7025:7458 7500:7958',
  ),
  (
    'near 8',
    301,
    142,
    1,
    '0:211 575:784 1100:1284 1575:1785 2000:2285 2500:2769 3150:3270 3600:3770 4100:4271 4550:4771 '
        '5100:5272 5525:5772 6000:6273 6475:6773 7150:7274 7577:7657 7600:7774',
  ),
  (
    'near 9',
    348,
    113,
    1,
    '0:228 225:401 749:901 1200:1402 1675:1902 2150:2386 2650:2887 3125:3387 3600:3888 4074:4388 '
        '4725:4889 5175:5389 5675:5890 6150:6390 6650:6891 7125:7391 7574:7892',
  ),
  (
    'near 10',
    312,
    634,
    0,
    '0:195 634:700 1051:1201 1401:1568 1850:2068 2301:2402 2326:2569 2778:2919 2801:3069 3251:3553 '
        '3775:4054 4401:4554 4876:5055 5351:5555 5851:6056 6301:6556 6775:7057 7275:7557 7925:8058',
  ),
  (
    'near 11',
    264,
    322,
    0,
    '0:166 231:417 726:734 750:917 1225:1418 1700:1918 2152:2302 2175:2419 2825:2919 3275:3420 '
        '3775:3920 4250:4404 4750:4905 5200:5405 5675:5906 6175:6406 6675:6907 7275:7407 7775:7908',
  ),
  (
    'near 12',
    451,
    131,
    0,
    '0:350 550:1001 1200:1501 1650:2002 2150:2502 2625:3003 3125:3503 3575:4004 4075:4504 4700:5005 '
        '5175:5505 5675:6006 6125:6506 6600:6990 7100:7490 7575:7991',
  ),
  (
    'far 1',
    1314,
    146,
    3,
    '0:467 26:667 146:968 150:1201 1500:1702 1900:2202 2400:2703 2675:3203 2950:3704 3252:3804 '
        '3275:4204 3800:4705 4300:5205 4975:5706 5152:6206 5775:6707 6225:7207 7125:7708 7425:8208 '
        '7825:8709',
  ),
  (
    'far 2',
    655,
    162,
    2,
    '0:67 298:567 798:1068 1248:1568 1323:1868 2223:2369 2473:2869 2973:3370 3399:3537 3423:3870 '
        '4223:4371 4448:4871 4898:5372 5598:5872 6273:6373 6498:6873 7000:6974 7023:7374 7499:7441 '
        '7523:7874',
  ),
  (
    'far 3',
    1317,
    184,
    0,
    '0:433 184:467 200:767 726:800 750:1268 825:1768 1325:2269 1850:2602 1875:2769 2450:3270 '
        '2700:3770 3225:4271 3825:4771 4600:5272 4850:5772 5300:6273 5775:6773 6477:6806 6500:7274 '
        '6700:7774 7450:8275 7925:8775',
  ),
  (
    'far 4',
    718,
    153,
    2,
    '0:100 200:583 350:601 500:1001 1300:1502 1500:2002 1950:2503 2625:2636 2650:3003 3475:3504 '
        '3700:4004 4175:4505 4650:4572 4675:5005 5350:5506 5525:6006 5975:6507 6700:7007 7376:7107 '
        '7400:7508 7575:8008',
  ),
  (
    'far 6',
    1351,
    159,
    0,
    '0:467 175:962 250:968 425:1468 575:1668 1450:2169 1551:2669 2025:3170 2600:3670 3575:4171 '
        '3775:4671 4175:5172 4625:5672 5525:6173 5700:6673 6100:7174 6751:7274 6775:7674 7650:8175 '
        '7900:8675',
  ),
  (
    'far 7',
    1300,
    145,
    0,
    '0:401 25:801 725:1301 800:1802 1300:2302 1950:2803 2650:3303 2975:3804 3350:4304 3901:4405 '
        '3925:4805 4550:5305 4850:5806 5550:6306 5950:6807 6725:7307 6850:7808 7325:8308 7825:8509 '
        '7850:8809',
  ),
  (
    'far 8',
    1276,
    160,
    0,
    '0:400 174:901 225:1068 1050:1568 1225:1635 1250:2069 1675:2569 2200:3036 2824:3537 2899:4037 '
        '3300:4538 4150:5038 4799:5539 4900:6039 5400:6540 5850:6543 5875:7040 6750:7541 6850:8041 '
        '7300:8542 7925:9042',
  ),
  (
    'far 9',
    1681,
    162,
    0,
    '0:400 425:900 650:1301 1125:1801 1300:2302 1500:2802 2025:3303 2775:3570 2800:3803 2875:4304 '
        '3475:4804 3950:5305 4725:5805 4825:6306 5175:6806 5800:7307 6625:7807 6775:8308 7250:8808 '
        '7750:9309',
  ),
  (
    'far 10',
    903,
    144,
    0,
    '0:166 250:667 400:1167 1125:1668 1675:2168 2375:2669 2500:3169 3050:3670 3550:4137 4400:4638 '
        '4700:5138 4975:5639 5450:6139 6550:6640 6825:7140 7150:7641 7577:7707 7600:8141',
  ),
  (
    'far 11',
    1064,
    163,
    0,
    '0:301 300:801 375:1302 850:1802 1425:2303 2250:2803 2400:3304 3050:3804 3525:4305 4300:4805 '
        '4550:5306 4950:5806 5425:6307 6425:6807 6700:7308 6900:7808 7525:8309',
  ),
  (
    'far 12',
    1181,
    190,
    0,
    '0:367 375:868 600:1368 1125:1869 1500:2369 2300:2870 2375:3370 2925:3871 3450:4338 4325:4838 '
        '4527:4939 4550:5339 4875:5839 5575:6340 6350:6840 6525:7341 6977:7441 7000:7841 7450:8342',
  ),
];

const _delay = 1.5, _piece = 0.5;

final class _Start {
  _Start((String, int, int, int, String) row)
    : name = row.$1,
      behind = row.$2 / 1000,
      moved = row.$3 / 1000,
      stood = row.$4,
      ends = [
        for (final each in row.$5.split(' '))
          (
            int.parse(each.split(':')[0]) / 1000,
            int.parse(each.split(':')[1]) / 1000,
          ),
      ];

  final String name;
  final double behind, moved;
  final int stood;
  final List<(double, double)> ends;

  double endAt(double time) => ends.lastWhere((each) => each.$1 <= time).$2;

  /// When the rule begins it, asked twenty times a second as the player asks.
  double byRule() {
    final rule = LiveStart();
    for (var time = 0.0; time < 5; time += 0.05) {
      final end = endAt(time);
      rule.saw(time, end);
      if (rule.mayBegin(
        now: time,
        position: 0,
        inHand: end,
        delay: _delay,
        behind: behind + time,
        piece: _piece,
      )) {
        return time;
      }
    }
    return 5;
  }

  /// How often the picture, begun [at] seconds after the first data, stands for 150 ms or more. It is played as
  /// dash.js slows it, by up to a tenth, by how far it is from its delay; and its pictures stop 0.15 s short of the
  /// buffer's end, as Chromium's did in the recordings.
  int stands(double at) {
    var position = 0.0, stood = 0.0;
    var times = 0;
    for (var time = at; time < ends.last.$1; time += 0.01) {
      final off = behind + time - position - _delay;
      position += 0.01 * (0.9 + 0.2 / (1 + math.exp(-5 * off)));
      if (position > endAt(time) - 0.15) {
        stood += 0.01;
      } else {
        if (stood >= 0.15) times++;
        stood = 0;
      }
    }
    return times;
  }
}

void main() {
  final starts = [for (final row in _recorded) _Start(row)];

  test('the replay stands where the recordings did, begun as they were', () {
    for (final start in starts) {
      if (start.stood > 0) {
        expect(start.stands(start.moved), greaterThan(0), reason: start.name);
      }
    }
    // One more than was seen to stand.
    expect([
      for (final start in starts)
        if (start.stood == 0 && start.stands(start.moved) > 0) start.name,
    ], hasLength(lessThan(2)));
  });

  test('by the rule none stands but the one that needs more than the delay, at little extra wait', () {
    final extra = <double>[];
    final stood = <String>[];
    for (final start in starts) {
      final at = math.max(start.moved, start.byRule());
      extra.add(at - start.moved);
      if (start.stands(at) > 0) stood.add(start.name);
    }
    extra.sort();
    // Its pieces 5 to 7 came 1.0 to 1.1 s late: with a piece's length, more than the delay.
    expect(stood, ['far 1']);
    expect(extra[extra.length ~/ 2], lessThan(0.15));
    expect(extra.last, lessThan(0.5));
  });

  bool may(
    LiveStart rule,
    double now, {
    double inHand = 0.5,
    double? piece = 0.5,
    double? behind,
  }) => rule.mayBegin(
    now: now,
    position: 10,
    inHand: inHand,
    delay: _delay,
    behind: behind,
    piece: piece,
  );

  test('one the whole delay behind now begins with anything in hand', () {
    final rule = LiveStart()..saw(100, 10.1);
    expect(may(rule, 100, inHand: 0.1, behind: 1.5), isTrue);
    expect(may(rule, 100, inHand: 0.1, behind: 0.4), isFalse);
    expect(may(rule, 100, inHand: 0, behind: 1.5), isFalse);
  });

  test('it waits for a piece and the margin past the position, counting the time since the piece came', () {
    final rule = LiveStart()..saw(100, 10.5);
    expect(may(rule, 100.15), isFalse);
    expect(may(rule, 100.25), isTrue);
    // Where no length is known, only the delay will do.
    expect(may(rule, 100.25, piece: null), isFalse);
  });

  test(
    'a late piece is waited out, and is not forgotten when the next is on time',
    () {
      final rule = LiveStart()..saw(100, 10.2);
      expect(may(rule, 100.45), isFalse);
      expect(may(rule, 100.55), isTrue);
      // 0.7 s after the first, for 0.2 s of the item.
      rule.saw(100.9, 10.4);
      expect(may(rule, 101.15), isFalse);
      expect(may(rule, 101.25), isTrue);
      rule.saw(101.11, 10.9);
      expect(may(rule, 101.15), isFalse);
    },
  );

  test('the first look counts until another piece has come', () {
    // The first may have been made long before it was asked for.
    final rule = LiveStart()..saw(100, 10.1);
    expect(may(rule, 100.45), isFalse);
    rule.saw(100.4, 10.9);
    expect(may(rule, 100.45), isTrue);
  });

  test('a picture and its sound that are appended apart are one piece', () {
    final rule = LiveStart()
      ..saw(100, 10.2)
      ..saw(100.5, 10.4)
      ..saw(100.53, 10.9)
      ..saw(101, 11.4);
    // As late as the whole says, 100.53 - 10.9, and not as its first half, 100.5 - 10.4.
    expect(may(rule, 100.55), isTrue);
  });
}
