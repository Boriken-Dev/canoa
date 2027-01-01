// Runs the browser's tests against media made here and served on 127.0.0.1:
//
//   dart tool/browser_tests.dart -- flutter test --platform chrome test/browser_engine_web_test.dart
//
// A browser test cannot start a server, so this starts it and gives the command after `--` its addresses as --dart-define.
// ffmpeg is CANEY_PLAYER_FFMPEG, else the one on the path; with none the tests skip and say so.
import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';
import 'dart:typed_data';

/// What a request carried, for the tests to ask about.
final _log = <Map<String, Object?>>[];

/// When the live list was first asked for: it begins then.
DateTime? _liveFrom;

/// When the live manifest began: half a minute before it was first asked for.
DateTime? _manifestFrom;

const _liveSegments = 60;

/// The pieces of a live list that has only begun.
var _young = 1;

/// When the manifest of the channel just tuned begins.
DateTime? _tunedFrom;

/// When the channel that comes in pieces was tuned.
DateTime? _partedFrom;

/// How late, in seconds, each half second of that channel comes after it ends, over and over. As measured of real
/// channels: one near, its pieces 0.0 to 0.2 s late and now and then 0.5, and one far, 0.2 to 0.8 s.
const _lateness = {
  'near': [
    0.36, 0.16, 0.16, 0.13, 0.10, 0.58, 0.12, 0.07, //
    0.07, 0.17, 0.05, 0.19, 0.14, 0.12, 0.12, 0.12,
  ],
  'far': [
    0.62, 0.34, 0.47, 0.22, 0.52, 0.22, 0.17, 0.71, //
    0.37, 0.69, 0.41, 0.39, 0.80, 0.39, 0.56, 0.24,
  ],
};

/// Where that channel's media times begin, in seconds: its manifest's time began hours before it was tuned.
const _partedBase = 14400;
const _partedSegments = 20;

/// Until it completes, a held stream sends no more than its first bytes.
var _streamGo = Completer<void>();

/// The length of `live.webm`, in seconds.
const _streamSeconds = 20;

/// When the list in parts was first asked for: it begins then, with sixteen parts.
DateTime? _partsFrom;

/// How late a piece of the list in parts is answered: so long, and so many times its own length.
var _heldFor = Duration.zero;
var _heldTimes = 0.0;

/// Whether that list names the part to come after its last.
var _hinted = true;

/// Under /stalls the pieces from this number on are not answered until it completes.
var _stallFrom = 0;
Completer<void>? _stall;

/// Under /nopicture, while it has not completed, no piece of the first representation (dlive's picture) is answered.
Completer<void>? _noPicture;

/// Until when the live manifest's server drops every connection.
DateTime? _goneUntil;

/// Next instant each server's shaped link is free to send more bytes, so concurrent requests share one bottleneck.
final _linkFree = <String, DateTime>{};

/// Waits until the link of [server] has carried [bytes] more. After the [first] of an answer the time goes on from
/// where it was, though a timer came late: lateness added up would make the link a third slower than it is said to be.
Future<void> _pace(
  String server,
  int bytes,
  int bytesPerSecond, {
  required bool first,
}) async {
  final now = DateTime.now();
  final free = _linkFree[server];
  final start = free != null && (!first || free.isAfter(now)) ? free : now;
  final span = Duration(microseconds: (bytes * 1000000) ~/ bytesPerSecond);
  final done = start.add(span);
  _linkFree[server] = done;
  final wait = done.difference(now);
  if (wait > Duration.zero) await Future<void>.delayed(wait);
}

const _partMilliseconds = 500;
const _partsInPiece = 4;
const _segmentSeconds = 2;
const _seconds = 12;

Future<void> main(List<String> arguments) async {
  final split = arguments.indexOf('--');
  if (split < 0 || split == arguments.length - 1) {
    stderr.writeln(
      'usage: dart tool/browser_tests.dart -- <flutter test command>',
    );
    exit(2);
  }
  final command = arguments.sublist(split + 1);
  final ffmpeg = await _ffmpeg();
  if (ffmpeg == null) {
    stderr.writeln(
      'SKIPPING THE BROWSER TESTS OF MEDIA: no ffmpeg (set CANEY_PLAYER_FFMPEG)',
    );
    exit(await _run(command));
  }
  final media = await Directory.systemTemp.createTemp('caney_player_media');
  try {
    await _make(ffmpeg, media);
    final elsewhere = await _serve(media, 'elsewhere', null);
    final ours = await _serve(
      media,
      'ours',
      'http://127.0.0.1:${elsewhere.port}',
    );
    // A port nothing listens on.
    final closed = await ServerSocket.bind(InternetAddress.loopbackIPv4, 0);
    final nobody = closed.port;
    await closed.close();
    final code = await _run([
      ...command,
      '--dart-define=CANEY_PLAYER_MEDIA=http://127.0.0.1:${ours.port}',
      '--dart-define=CANEY_PLAYER_ELSEWHERE=http://127.0.0.1:${elsewhere.port}',
      '--dart-define=CANEY_PLAYER_NOBODY=http://127.0.0.1:$nobody',
    ], await _soundingChrome(media));
    await ours.close(force: true);
    await elsewhere.close(force: true);
    exitCode = code;
  } finally {
    await media.delete(recursive: true);
  }
  exit(exitCode);
}

Future<int> _run(
  List<String> command, [
  Map<String, String>? environment,
]) async {
  final process = await Process.start(
    command.first,
    command.sublist(1),
    environment: environment,
    mode: ProcessStartMode.inheritStdio,
  );
  return process.exitCode;
}

/// Chrome gives a page no sound before a press and a test cannot press, and `flutter test` takes no browser flags: this is a Chrome
/// that may play sound and puts none through the speakers, for CHROME_EXECUTABLE. Flutter closes it over its debugging protocol, so it ends with the Chrome it started.
Future<Map<String, String>> _soundingChrome(Directory folder) async {
  final chrome =
      Platform.environment['CHROME_EXECUTABLE'] ?? _installedChrome();
  const flags = ['--autoplay-policy=no-user-gesture-required', '--mute-audio'];
  if (Platform.isWindows) {
    final source = File('${folder.path}/chrome.dart')
      ..writeAsStringSync('''
import 'dart:io';

Future<void> main(List<String> arguments) async {
  final chrome = await Process.start(Platform.environment['CANEY_PLAYER_CHROME']!, [${flags.map((flag) => "'$flag'").join(', ')}, ...arguments]);
  chrome.stdout.listen(stdout.add);
  chrome.stderr.listen(stderr.add);
  exit(await chrome.exitCode);
}
''');
    final built = '${folder.path}/chrome.exe';
    final result = await Process.run(Platform.resolvedExecutable, [
      'compile',
      'exe',
      source.path,
      '-o',
      built,
    ]);
    if (result.exitCode != 0) {
      throw StateError('no wrapper of Chrome: ${result.stderr}');
    }
    return {'CHROME_EXECUTABLE': built, 'CANEY_PLAYER_CHROME': chrome};
  }
  final script = File('${folder.path}/chrome.sh')
    ..writeAsStringSync(
      '#!/bin/sh\nexec "\$CANEY_PLAYER_CHROME" ${flags.join(' ')} "\$@"\n',
    );
  await Process.run('chmod', ['+x', script.path]);
  return {'CHROME_EXECUTABLE': script.path, 'CANEY_PLAYER_CHROME': chrome};
}

String _installedChrome() {
  if (Platform.isMacOS) {
    return '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
  }
  if (!Platform.isWindows) return 'google-chrome';
  for (final root in ['PROGRAMFILES', 'PROGRAMFILES(X86)', 'LOCALAPPDATA']) {
    final path =
        '${Platform.environment[root]}\\Google\\Chrome\\Application\\chrome.exe';
    if (File(path).existsSync()) return path;
  }
  throw StateError('no Chrome: set CHROME_EXECUTABLE');
}

Future<String?> _ffmpeg() async {
  final named = Platform.environment['CANEY_PLAYER_FFMPEG'] ?? 'ffmpeg';
  try {
    final result = await Process.run(named, ['-version']);
    return result.exitCode == 0 ? named : null;
  } on ProcessException {
    return null;
  }
}

Future<void> _make(String ffmpeg, Directory media) async {
  Future<void> run(List<String> arguments, [String folder = '.']) async {
    final result = await Process.run(ffmpeg, [
      '-hide_banner',
      '-loglevel',
      'error',
      '-y',
      ...arguments,
    ], workingDirectory: '${media.path}/$folder');
    if (result.exitCode != 0) {
      throw StateError('ffmpeg failed: ${result.stderr}');
    }
  }

  for (final folder in [
    'hls/low', 'hls/high', 'hls/en', 'hls/es', 'hls/subs', 'live', 'dash', //
    'long', 'dlive', 'enc', 'parts', 'parted',
  ]) {
    await Directory('${media.path}/$folder').create(recursive: true);
  }
  List<String> picture(String size, [int seconds = _seconds]) => [
    '-f', 'lavfi', '-i', 'testsrc2=size=$size:rate=30:duration=$seconds', //
  ];
  List<String> tone(int hertz, [int seconds = _seconds]) => [
    '-f',
    'lavfi',
    '-i',
    'sine=frequency=$hertz:sample_rate=48000:duration=$seconds', //
  ];
  const h264 = [
    '-c:v',
    'libx264',
    '-profile:v',
    'baseline',
    '-level',
    '3.0',
    '-pix_fmt',
    'yuv420p', //
    '-g',
    '30',
    '-keyint_min',
    '30',
    '-sc_threshold',
    '0',
    '-preset',
    'veryfast',
  ];
  const aac = ['-c:a', 'aac', '-b:a', '64k', '-ac', '2'];
  List<String> hls(String name) => [
    '-f',
    'hls',
    '-hls_time',
    '$_segmentSeconds',
    '-hls_playlist_type',
    'vod', //
    '-hls_segment_filename', '$name%03d.ts', 'list.m3u8',
  ];

  await run([
    ...picture('640x360'), ...tone(440), ...h264, ...aac, //
    '-movflags', '+faststart', 'film.mp4',
  ]);
  await run([
    ...picture('320x180'),
    ...h264,
    '-b:v',
    '150k',
    ...hls('s'),
  ], 'hls/low');
  await run([
    ...picture('640x360'),
    ...h264,
    '-b:v',
    '600k',
    ...hls('s'),
  ], 'hls/high');
  await run([...tone(440), ...aac, ...hls('s')], 'hls/en');
  await run([...tone(880), ...aac, ...hls('s')], 'hls/es');
  // One picture and sound together, long enough to be a live item for a test.
  const long = _liveSegments * _segmentSeconds;
  await run([
    ...picture('160x90', long),
    ...tone(440, long),
    ...h264,
    '-b:v',
    '100k',
    ...aac, //
    ...hls('s'),
  ], 'live');
  // The parts of a list in parts: each a file, and four of them in a row a whole piece.
  // Large enough that a part takes well over the 20 ms a measure of the link needs.
  await run([
    ...picture('320x180', 120),
    ...tone(440, 120),
    ...h264,
    '-g',
    '15',
    '-keyint_min',
    '15',
    '-b:v',
    '400k',
    ...aac, //
    '-f',
    'hls',
    '-hls_time',
    '${_partMilliseconds / 1000}',
    '-hls_playlist_type',
    'vod',
    '-hls_segment_filename', 's%03d.ts', 'all.m3u8',
  ], 'parts');
  await run([
    ...picture('320x180'), ...picture('640x360'), ...tone(440), ...tone(880), //
    '-map', '0:v', '-map', '1:v', '-map', '2:a', '-map', '3:a',
    ...h264, '-b:v:0', '150k', '-b:v:1', '600k', ...aac,
    '-f',
    'dash',
    '-seg_duration',
    '$_segmentSeconds',
    '-use_template',
    '1',
    '-use_timeline',
    '0',
    '-adaptation_sets', 'id=0,streams=0,1 id=1,streams=2 id=2,streams=3',
    'manifest.mpd',
  ], 'dash');

  // Two sizes of a longer item, as a manifest and as lists of the same pieces.
  await run([
    ...picture('160x90', 60), ...picture('320x180', 60), ...tone(440, 60), //
    '-map', '0:v', '-map', '1:v', '-map', '2:a',
    ...h264, '-b:v:0', '100k', '-b:v:1', '500k', ...aac,
    '-f',
    'dash',
    '-seg_duration',
    '$_segmentSeconds',
    '-use_template',
    '1',
    '-use_timeline',
    '0',
    '-adaptation_sets',
    'id=0,streams=v id=1,streams=a',
    '-hls_playlist',
    '1',
    'manifest.mpd',
  ], 'long');
  // What a live manifest is made of.
  await run([
    ...picture('160x90', 90),
    ...tone(440, 90),
    ...h264,
    '-b:v',
    '100k',
    ...aac, //
    '-f',
    'dash',
    '-seg_duration',
    '$_segmentSeconds',
    '-use_template',
    '1',
    '-use_timeline',
    '0',
    '-adaptation_sets', 'id=0,streams=v id=1,streams=a', 'manifest.mpd',
  ], 'dlive');
  // Segments in fragments of half a second, each to be sent as it is made.
  const seconds = _partedSegments * _segmentSeconds;
  await run([
    ...picture('160x90', seconds),
    ...tone(440, seconds),
    ...h264,
    '-g',
    '15',
    '-keyint_min',
    '15',
    '-b:v',
    '100k',
    ...aac, //
    '-f',
    'dash',
    '-seg_duration',
    '$_segmentSeconds',
    '-frag_duration',
    '${_partMilliseconds / 1000}',
    '-frag_type',
    'duration',
    '-use_template',
    '1',
    '-use_timeline',
    '0',
    '-adaptation_sets', 'id=0,streams=v id=1,streams=a', 'manifest.mpd',
  ], 'parted');
  // A list whose pieces need a key, named where the test's server puts it.
  await File('${media.path}/enc/enc.key')
      .writeAsBytes(List.generate(16, (i) => i * 7 + 1));
  await File('${media.path}/enc/info').writeAsString('KEYPLACE\nenc.key\n');
  await run([
    ...picture('160x90', 8), ...h264, '-b:v', '100k', //
    '-f',
    'hls',
    '-hls_time',
    '$_segmentSeconds',
    '-hls_playlist_type',
    'vod',
    '-hls_key_info_file',
    'info',
    '-hls_segment_filename', 's%03d.ts', 'list.m3u8',
  ], 'enc');
  // One response that says neither its length nor the item's, for a stream that never ends.
  await run([
    ...picture('160x90', 20),
    ...tone(440, 20),
    '-c:v',
    'libvpx',
    '-deadline',
    'realtime',
    '-b:v',
    '100k', //
    '-c:a', 'libvorbis', '-f', 'webm', '-live', '1', 'stream.webm',
  ]);

  // What a live source sends: thick enough that a browser, which takes a response in blocks of some 32 KB, has it as
  // it comes.
  await run([
    ...picture('320x180', _streamSeconds),
    ...tone(440, _streamSeconds),
    '-c:v', 'libvpx', '-deadline', 'realtime', //
    '-b:v', '1500k', '-minrate', '1500k', '-maxrate', '1500k',
    '-c:a', 'libvorbis', '-f', 'webm', '-live', '1', 'live.webm',
  ]);
  // A radio station, thick for the same reason.
  await run([
    ...tone(440, _streamSeconds),
    '-c:a', 'libmp3lame', '-b:a', '320k', 'radio.mp3', //
  ]);

  // Cues for the whole length, so that any place has a line.
  String vtt(String line, {bool mapped = false}) =>
      'WEBVTT\n'
      '${mapped ? 'X-TIMESTAMP-MAP=MPEGTS:126000,LOCAL:00:00:00.000\n' : ''}'
      '\n00:00:00.000 --> 00:00:30.000\n<i>$line</i>\n';
  for (final (language, line) in [
    ('es', 'Hola mundo'),
    ('en', 'Hello world'),
  ]) {
    await File('${media.path}/hls/subs/$language.vtt')
        .writeAsString(vtt(line, mapped: true));
    await File('${media.path}/hls/subs/$language.m3u8').writeAsString(
      '#EXTM3U\n#EXT-X-TARGETDURATION:$_seconds\n#EXT-X-VERSION:3\n#EXT-X-MEDIA-SEQUENCE:0\n'
      '#EXT-X-PLAYLIST-TYPE:VOD\n#EXTINF:$_seconds.0,\n$language.vtt\n#EXT-X-ENDLIST\n',
    );
  }
  await File(
    '${media.path}/beside.srt',
  ).writeAsString('1\r\n00:00:00,000 --> 00:00:30,000\r\n<i>Al lado</i>\r\n');
  await File('${media.path}/dash/es.vtt').writeAsString(vtt('Hola mundo'));
  await File('${media.path}/dash/en.ttml').writeAsString(
    '<?xml version="1.0" encoding="utf-8"?>\n'
    '<tt xmlns="http://www.w3.org/ns/ttml" xml:lang="en"><body><div>'
    '<p begin="00:00:00.000" end="00:00:30.000">Hello <span>wide</span><br/>world</p>'
    '</div></body></tt>\n',
  );
  await File('${media.path}/hls/master.m3u8').writeAsString(_master(''));
  final manifest = File('${media.path}/dash/manifest.mpd');
  var mpd = await manifest.readAsString();
  // This ffmpeg writes no languages and no text set.
  var sound = 0;
  mpd = mpd.replaceAllMapped(
    RegExp(r'<AdaptationSet ([^>]*contentType="audio"[^>]*)>'),
    (match) {
      return '<AdaptationSet lang="${['en', 'es'][sound++]}" ${match[1]}>';
    },
  );
  mpd = mpd.replaceFirst(
    '</Period>',
    '<AdaptationSet id="9" contentType="text" mimeType="text/vtt" lang="es">'
        '<Representation id="subs" bandwidth="256"><BaseURL>es.vtt</BaseURL></Representation>'
        '</AdaptationSet>'
        '<AdaptationSet id="10" contentType="text" mimeType="application/ttml+xml" lang="en">'
        '<Representation id="ttml" bandwidth="256"><BaseURL>en.ttml</BaseURL></Representation>'
        '</AdaptationSet></Period>',
  );
  await manifest.writeAsString(mpd);
}

/// The main list, its media lists under [base].
String _master(String base) =>
    '#EXTM3U\n'
    '#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID="aud",NAME="English",LANGUAGE="en",DEFAULT=YES,AUTOSELECT=YES,URI="${base}en/list.m3u8"\n'
    '#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID="aud",NAME="Espanol",LANGUAGE="es",AUTOSELECT=YES,URI="${base}es/list.m3u8"\n'
    '#EXT-X-MEDIA:TYPE=SUBTITLES,GROUP-ID="subs",NAME="English",LANGUAGE="en",DEFAULT=YES,AUTOSELECT=YES,URI="${base}subs/en.m3u8"\n'
    '#EXT-X-MEDIA:TYPE=SUBTITLES,GROUP-ID="subs",NAME="Espanol",LANGUAGE="es",AUTOSELECT=YES,URI="${base}subs/es.m3u8"\n'
    '#EXT-X-STREAM-INF:BANDWIDTH=250000,RESOLUTION=320x180,CODECS="avc1.42c01e,mp4a.40.2",AUDIO="aud",SUBTITLES="subs"\n'
    '${base}low/list.m3u8\n'
    '#EXT-X-STREAM-INF:BANDWIDTH=800000,RESOLUTION=640x360,CODECS="avc1.42c01e,mp4a.40.2",AUDIO="aud",SUBTITLES="subs"\n'
    '${base}high/list.m3u8\n';

String _live() {
  final from = _liveFrom ??= DateTime.now();
  final passed = DateTime.now().difference(from).inSeconds ~/ _segmentSeconds;
  final last = (5 + passed).clamp(0, _liveSegments - 1);
  final first = (last - 5).clamp(0, last);
  return [
    '#EXTM3U',
    '#EXT-X-VERSION:3',
    '#EXT-X-TARGETDURATION:$_segmentSeconds',
    '#EXT-X-MEDIA-SEQUENCE:$first',
    for (var i = first; i <= last; i++) ...[
      '#EXTINF:$_segmentSeconds.0,',
      's${'$i'.padLeft(3, '0')}.ts',
    ],
    '',
  ].join('\n');
}

/// A live manifest of a channel tuned when it was first asked for: one piece made, one more for each piece's length
/// that passes. [timeline]: it names the pieces made; else they go by the clock. Its period begins [start] seconds into
/// the manifest's time. It asks to be played [delay] seconds behind its newest.
String _tuned(
  String own, {
  required bool timeline,
  int start = 0,
  String delay = '4',
}) {
  final now = DateTime.now().toUtc();
  final from = _tunedFrom ??= now.subtract(
    const Duration(seconds: _segmentSeconds),
  );
  final made = now.difference(from).inSeconds ~/ _segmentSeconds;
  var mpd = own
      .replaceFirst(
        'type="static"',
        'type="dynamic" availabilityStartTime="${from.subtract(Duration(seconds: start)).toIso8601String()}" '
            'publishTime="${now.toIso8601String()}" minimumUpdatePeriod="PT1S" timeShiftBufferDepth="PT30S" '
            'suggestedPresentationDelay="PT${delay}S"',
      )
      .replaceFirst(RegExp(r'\s+mediaPresentationDuration="[^"]*"'), '')
      .replaceFirst(
        RegExp('<Period id="0" start="[^"]*"'),
        '<Period id="0" start="PT${start}S"',
      )
      .replaceFirst(
        '</MPD>',
        '<UTCTiming schemeIdUri="urn:mpeg:dash:utc:direct:2014" value="${now.toIso8601String()}"/></MPD>',
      );
  if (timeline) {
    mpd = mpd.replaceAllMapped(
      RegExp(
        '<SegmentTemplate [^>]*?(initialization="[^"]*")[^>]*?(media="[^"]*")[^>]*?/?>(\\s*</SegmentTemplate>)?',
      ),
      (m) =>
          '<SegmentTemplate timescale="1000" ${m[1]} ${m[2]} startNumber="1"><SegmentTimeline>'
          '<S t="0" d="${_segmentSeconds * 1000}" r="${made - 1}"/></SegmentTimeline></SegmentTemplate>',
    );
  }
  return mpd;
}

/// The manifest of a channel tuned now that comes in pieces, written early: it lists segments that are still to be
/// made. Its time began hours ago, so that by the clock it keeps a whole window, of which all but the newest is not
/// there. Its first segment has [first] pieces, and it is played 1.5 s behind.
String _partedManifest(int first) {
  final now = DateTime.now().toUtc();
  final skipped = _partsInPiece - first;
  final began = _partedFrom!.subtract(
    Duration(milliseconds: _partedBase * 1000 + skipped * _partMilliseconds),
  );
  final made = now.difference(_partedFrom!).inSeconds ~/ _segmentSeconds;
  final listed = min(_partedSegments, made + 4);
  const whole = _segmentSeconds * 1000;
  final timeline = [
    '<S t="${_partedBase * 1000 + skipped * _partMilliseconds}" d="${first * _partMilliseconds}"/>',
    for (var i = 1; i < listed; i++)
      '<S t="${_partedBase * 1000 + i * whole}" d="$whole"/>',
  ].join();
  String set(int id, String type, String codecs) =>
      '<AdaptationSet id="$id" contentType="$type" mimeType="$type/mp4" segmentAlignment="true" startWithSAP="1">'
      '<Representation id="$id" bandwidth="100000" codecs="$codecs">'
      '<SegmentTemplate timescale="1000" media="chunk-stream\$RepresentationID\$-\$Number\$.m4s" '
      'initialization="init-stream\$RepresentationID\$.m4s" availabilityTimeOffset="1.500" '
      'availabilityTimeComplete="false" startNumber="1"><SegmentTimeline>$timeline</SegmentTimeline>'
      '</SegmentTemplate></Representation></AdaptationSet>';
  return '<?xml version="1.0" encoding="UTF-8"?>'
      '<MPD xmlns="urn:mpeg:dash:schema:mpd:2011" profiles="urn:mpeg:dash:profile:isoff-live:2011" type="dynamic" '
      'availabilityStartTime="${began.toIso8601String()}" publishTime="${now.toIso8601String()}" '
      'minimumUpdatePeriod="PT2S" minBufferTime="PT1S" timeShiftBufferDepth="PT6S" '
      'suggestedPresentationDelay="PT1.500S">'
      '<ServiceDescription id="0"><Latency target="1500"/></ServiceDescription>'
      '<Period id="p0" start="PT0S">'
      '${set(0, 'video', 'avc1.42c01e')}'
      '${set(1, 'audio', 'mp4a.40.2')}</Period>'
      '<UTCTiming schemeIdUri="urn:mpeg:dash:utc:direct:2014" value="${now.toIso8601String()}"/></MPD>';
}

/// Where the first box named [name] begins in [bytes], inside [from] to [to]; null: not there.
int? _box(Uint8List bytes, String name, [int from = 0, int? to]) {
  final data = ByteData.sublistView(bytes);
  for (var at = from; at + 8 <= (to ?? bytes.length);) {
    final size = data.getUint32(at);
    final kind = String.fromCharCodes(bytes, at + 4, at + 8);
    if (kind == name) return at;
    if (const {'moov', 'trak', 'mdia', 'moof', 'traf'}.contains(kind)) {
      final inside = _box(bytes, name, at + 8, at + size);
      if (inside != null) return inside;
    }
    at += size;
  }
  return null;
}

/// The fragments of a segment, each a `moof` and its `mdat`, their decode times moved [ticks] on.
List<Uint8List> _fragments(Uint8List segment, int ticks) {
  final data = ByteData.sublistView(segment);
  final fragments = <Uint8List>[];
  int? moof;
  for (var at = 0; at + 8 <= segment.length;) {
    final size = data.getUint32(at);
    final kind = String.fromCharCodes(segment, at + 4, at + 8);
    if (kind == 'moof') moof = at;
    if (kind == 'mdat' && moof != null) {
      final fragment = Uint8List.fromList(
        Uint8List.sublistView(segment, moof, at + size),
      );
      final time = _box(fragment, 'tfdt')!;
      final held = ByteData.sublistView(fragment);
      // Version 1: the time has 64 bits.
      held.setUint64(time + 12, held.getUint64(time + 12) + ticks);
      fragments.add(fragment);
      moof = null;
    }
    at += size;
  }
  return fragments;
}

/// One segment of the channel that comes in pieces: each piece is sent when it is made, and as late as [late] says.
Future<void> _partedSegment(
  HttpResponse response,
  Directory media, {
  required int stream,
  required int number,
  required int first,
  required List<double> late,
}) async {
  final init = await File('${media.path}/parted/init-stream$stream.m4s')
      .readAsBytes();
  final header = _box(init, 'mdhd')!;
  final scale = ByteData.sublistView(init)
      .getUint32(header + (init[header + 8] == 1 ? 28 : 20));
  final file = File(
    '${media.path}/parted/chunk-stream$stream-${'$number'.padLeft(5, '0')}.m4s',
  );
  final fragments = _fragments(await file.readAsBytes(), _partedBase * scale);
  final skipped = _partsInPiece - first;
  response.headers.set('Content-Type', 'video/iso.segment');
  response.bufferOutput = false;
  for (var i = number == 1 ? skipped : 0; i < fragments.length; i++) {
    final piece = (number - 1) * _partsInPiece + i - skipped;
    final due = _partedFrom!.add(
      Duration(
        milliseconds:
            (piece + 1) * _partMilliseconds +
            (late[piece % late.length] * 1000).round(),
      ),
    );
    final wait = due.difference(DateTime.now());
    if (wait > Duration.zero) await Future<void>.delayed(wait);
    response.add(fragments[i]);
    await response.flush();
  }
  return response.close();
}

/// A live source: [bytes] in one response that does not end, its first [lead] seconds at once and the rest no faster than
/// it plays. With [held] the rest waits for `/stream/go`; with [ends] the answer ends after the first seconds.
Future<void> _liveStream(
  HttpResponse response,
  Uint8List bytes, {
  required double lead,
  required bool held,
  required bool ends,
  String type = 'video/webm',
}) async {
  response.headers.set('Content-Type', type);
  response.bufferOutput = false;
  final rate = bytes.length / _streamSeconds;
  var sent = min(bytes.length, max(512, (rate * lead).round()));
  response.add(Uint8List.sublistView(bytes, 0, sent));
  await response.flush();
  if (ends) return response.close();
  if (held) await _streamGo.future;
  final from = DateTime.now();
  final first = sent;
  while (sent < bytes.length) {
    await Future<void>.delayed(const Duration(milliseconds: 100));
    final made = DateTime.now().difference(from).inMicroseconds / 1e6;
    final due = min(bytes.length, first + (rate * made).round());
    if (due == sent) continue;
    response.add(Uint8List.sublistView(bytes, sent, due));
    await response.flush();
    sent = due;
  }
}

/// The file of part [i] of the list in parts.
String _part(Directory media, int i) =>
    '${media.path}/parts/s${'$i'.padLeft(3, '0')}.ts';

/// The list in parts as it is now, or once it has what `_HLS_msn` and `_HLS_part` ask for. With [sizes], the lengths of the
/// part files, each part is a byte range of its whole piece.
Future<String> _parts(Map<String, String> asked, [List<int>? sizes]) async {
  // Long enough begun to have some pieces to start on.
  final from = _partsFrom ??= DateTime.now().subtract(
    const Duration(seconds: 8),
  );
  final sequence = int.tryParse(asked['_HLS_msn'] ?? '');
  if (sequence != null) {
    final part = int.tryParse(asked['_HLS_part'] ?? '') ?? _partsInPiece - 1;
    final wanted = sequence * _partsInPiece + part + 1;
    final wait = from
        .add(Duration(milliseconds: wanted * _partMilliseconds))
        .difference(DateTime.now());
    if (wait > Duration.zero) await Future<void>.delayed(wait);
  }
  final made =
      DateTime.now().difference(from).inMilliseconds ~/ _partMilliseconds;
  final whole = made ~/ _partsInPiece;
  final first = max(0, whole - 6);
  const seconds = _partMilliseconds / 1000;
  String part(int i) {
    var from = 'URI="s${'$i'.padLeft(3, '0')}.ts"';
    if (sizes != null) {
      final first = i - i % _partsInPiece;
      final before = sizes.sublist(first, i).fold(0, (sum, size) => sum + size);
      from = 'URI="w${i ~/ _partsInPiece}.ts",BYTERANGE="${sizes[i]}@$before"';
    }
    return '#EXT-X-PART:DURATION=$seconds,$from,INDEPENDENT=YES';
  }

  return [
    '#EXTM3U',
    '#EXT-X-VERSION:6',
    '#EXT-X-TARGETDURATION:$_segmentSeconds',
    '#EXT-X-SERVER-CONTROL:CAN-BLOCK-RELOAD=YES,PART-HOLD-BACK=1.5',
    '#EXT-X-PART-INF:PART-TARGET=$seconds',
    '#EXT-X-MEDIA-SEQUENCE:$first',
    for (var piece = first; piece < whole; piece++) ...[
      if (piece >= whole - 4)
        for (var i = 0; i < _partsInPiece; i++) part(piece * _partsInPiece + i),
      '#EXTINF:$_segmentSeconds.0,',
      'w$piece.ts',
    ],
    for (var i = whole * _partsInPiece; i < made; i++) part(i),
    if (_hinted)
      '#EXT-X-PRELOAD-HINT:TYPE=PART,URI="s${'$made'.padLeft(3, '0')}.ts"',
    '',
  ].join('\n');
}

const _types = {
  'm3u8': 'application/vnd.apple.mpegurl',
  'ts': 'video/mp2t',
  'mp4': 'video/mp4',
  'm4s': 'video/iso.segment',
  'mpd': 'application/dash+xml',
  'vtt': 'text/vtt',
  'ttml': 'application/ttml+xml',
  'srt': 'application/x-subrip',
};

Future<HttpServer> _serve(
  Directory media,
  String name,
  String? elsewhere,
) async {
  final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
  server.listen((request) async {
    try {
      await _answer(request, media, name, elsewhere);
    } on Object {
      // The browser lets requests go as ways are closed.
    }
  });
  return server;
}

Future<void> _answer(
  HttpRequest request,
  Directory media,
  String name,
  String? elsewhere,
) async {
  final response = request.response;
  response.headers
    ..set('Access-Control-Allow-Origin', '*')
    ..set('Access-Control-Allow-Headers', 'Authorization, X-Ticket, Range')
    ..set('Access-Control-Allow-Methods', 'GET, HEAD, OPTIONS')
    ..set('Cache-Control', 'no-store');
  if (request.method == 'OPTIONS') {
    response.statusCode = 204;
    return response.close();
  }
  var path = request.uri.path;
  if (path == '/player-policy') {
    final readme = await File.fromUri(Platform.script.resolve('../README.md'))
        .readAsString();
    final policy = RegExp(r'```csp\s+([\s\S]+?)```').firstMatch(readme)?[1];
    if (policy == null) {
      response.statusCode = HttpStatus.notFound;
      return response.close();
    }
    response.headers.contentType = ContentType.text;
    response.write(policy);
    return response.close();
  }
  if (path == '/log') {
    response.headers.contentType = ContentType.json;
    response.write(jsonEncode(_log));
    if (request.uri.query == 'clear') _log.clear();
    return response.close();
  }
  _log.add({
    'server': name,
    'method': request.method,
    'path': path,
    'authorization': request.headers.value('authorization'),
    'ticket': request.headers.value('x-ticket'),
    'range': request.headers.value('range'),
  });

  if (path == '/link/gone') {
    _goneUntil = DateTime.now().add(
      Duration(seconds: int.parse(request.uri.queryParameters['seconds']!)),
    );
    response.write('gone');
    return response.close();
  }
  if (path.startsWith('/dlive/') &&
      (_goneUntil?.isAfter(DateTime.now()) ?? false)) {
    final socket = await response.detachSocket(writeHeaders: false);
    return socket.destroy();
  }

  Future<void> say(int status, String type, String body) {
    response.statusCode = status;
    response.headers.set('Content-Type', type);
    response.write(body);
    return response.close();
  }

  // The package's scripts: Flutter's test server gives no assets.
  if (path.startsWith('/assets/') && !path.contains('..')) {
    response.headers.set('Content-Type', 'text/javascript; charset=utf-8');
    await response.addStream(
      File.fromUri(Platform.script.resolve('..$path')).openRead(),
    );
    return response.close();
  }

  final list = _types['m3u8']!;
  if (path.startsWith('/401/')) return say(401, 'text/plain', 'who');
  if (path.startsWith('/503/')) return say(503, 'text/plain', 'busy');
  if (path.startsWith('/never/')) return;
  if (path.startsWith('/broken/')) return say(200, list, 'this is no list');
  // /shaped/<lagMs>/<bytesPerSec>/... holds media pieces by lagMs and paces their bodies over one shared server link.
  var shapeLagMs = 0;
  var shapeBytesPerSec = 0;
  final shaped = RegExp(r'^/shaped/(\d+)/(\d+)(/.*)$').firstMatch(path);
  if (shaped != null) {
    shapeLagMs = int.parse(shaped[1]!);
    shapeBytesPerSec = int.parse(shaped[2]!);
    path = shaped[3]!;
  }
  // List on this server whose pieces live on `elsewhere` under /shaped/200/200000/.
  if (path == '/shaped-away/list.m3u8') {
    final own = await File('${media.path}/hls/high/list.m3u8').readAsString();
    return say(
      200,
      list,
      own.replaceAllMapped(
        RegExp(r'^s\d+\.ts$', multiLine: true),
        (m) => '$elsewhere/shaped/200/200000/hls/high/${m[0]}',
      ),
    );
  }
  if (path == '/shaped-redirect/list.m3u8') {
    response.statusCode = 302;
    response.headers.set(
      'Location',
      '$elsewhere/shaped/200/200000/hls/high/list.m3u8',
    );
    return response.close();
  }
  // What follows /late, with pieces that come so late that a live list has moved on past its first ones.
  if (path.startsWith('/late/')) {
    path = path.substring('/late'.length);
    if (path.endsWith('.ts')) {
      await Future<void>.delayed(const Duration(seconds: 5));
    }
  }
  // What follows /converts, from a server that makes each piece after the first one as it is asked for.
  if (path.startsWith('/converts/')) {
    path = path.substring('/converts'.length);
    if (path.endsWith('.ts') && !path.endsWith('/s000.ts')) {
      await Future<void>.delayed(const Duration(seconds: 2));
    }
  }
  if (path == '/live/list.m3u8') return say(200, list, _live());
  // `lead`: the seconds sent at once. `held`: no more until `/stream/go`. `ends`: no more at all.
  // `/stream/radio` is the same of sound alone.
  if (path == '/stream/live' || path == '/stream/radio') {
    final asked = request.uri.queryParameters;
    final radio = path == '/stream/radio';
    return _liveStream(
      response,
      await File('${media.path}/${radio ? 'radio.mp3' : 'live.webm'}')
          .readAsBytes(),
      lead: double.parse(asked['lead']!),
      held: asked.containsKey('held'),
      ends: asked.containsKey('ends'),
      type: radio ? 'audio/mpeg' : 'video/webm',
    );
  }
  if (path == '/stream/go') {
    if (!_streamGo.isCompleted) _streamGo.complete();
    return say(200, 'text/plain', 'going');
  }
  if (path == '/live/reset') {
    _liveFrom = null;
    _manifestFrom = null;
    _young = 1;
    _tunedFrom = null;
    _partedFrom = null;
    _streamGo = Completer<void>();
    _partsFrom = null;
    _heldFor = Duration.zero;
    _heldTimes = 0;
    _hinted = true;
    _goneUntil = null;
    _stall?.complete();
    _stall = null;
    _noPicture?.complete();
    _noPicture = null;
    return say(200, 'text/plain', 'reset');
  }
  if (path == '/nopicture/hold') {
    _noPicture = Completer<void>();
    return say(200, 'text/plain', 'held');
  }
  if (path == '/nopicture/go') {
    _noPicture?.complete();
    _noPicture = null;
    return say(200, 'text/plain', 'let go');
  }
  if (path.startsWith('/nopicture/')) {
    path = path.substring('/nopicture'.length);
    if (path.contains('/chunk-stream0-')) await _noPicture?.future;
  }
  if (path == '/stalls/from') {
    _stallFrom = int.parse(request.uri.queryParameters['piece']!);
    _stall = Completer<void>();
    return say(200, 'text/plain', 'held');
  }
  if (path == '/stalls/go') {
    _stall?.complete();
    _stall = null;
    return say(200, 'text/plain', 'let go');
  }
  if (path.startsWith('/stalls/')) {
    path = path.substring('/stalls'.length);
    final piece = RegExp(r'chunk-stream\d+-(\d+)\.m4s$').firstMatch(path);
    if (piece != null && int.parse(piece[1]!) >= _stallFrom) {
      await _stall?.future;
    }
  }
  if (path == '/parts/held') {
    final asked = request.uri.queryParameters;
    _heldFor = Duration(milliseconds: int.parse(asked['ms'] ?? '0'));
    _heldTimes = double.parse(asked['times'] ?? '0');
    _hinted = asked['hint'] != 'no';
    return say(200, 'text/plain', 'held');
  }
  if (path == '/parts/list.m3u8') {
    return say(200, list, await _parts(request.uri.queryParameters));
  }
  if (path == '/parts/ranged.m3u8') {
    final sizes = [
      for (var i = 0; File(_part(media, i)).existsSync(); i++)
        File(_part(media, i)).lengthSync(),
    ];
    return say(200, list, await _parts(request.uri.queryParameters, sizes));
  }
  // `s012.ts` is a part, `w3.ts` the whole piece of parts 12 to 15.
  if (path.startsWith('/parts/') && path.endsWith('.ts')) {
    final pieceName = path.substring(
      '/parts/'.length,
      path.length - '.ts'.length,
    );
    final count = pieceName.startsWith('w') ? _partsInPiece : 1;
    final number = int.parse(pieceName.substring(1));
    await Future<void>.delayed(
      _heldFor +
          Duration(
            milliseconds: (_heldTimes * count * _partMilliseconds).round(),
          ),
    );
    response.headers.set('Content-Type', _types['ts']!);
    var bytes = <int>[];
    for (var i = 0; i < count; i++) {
      bytes.addAll(await File(_part(media, number * count + i)).readAsBytes());
    }
    final range = RegExp(r'^bytes=(\d+)-(\d+)$')
        .firstMatch(request.headers.value('range') ?? '');
    if (range != null) {
      final from = int.parse(range[1]!), to = int.parse(range[2]!);
      response.statusCode = 206;
      response.headers.set('Content-Range', 'bytes $from-$to/${bytes.length}');
      bytes = bytes.sublist(from, to + 1);
    }
    if (shapeBytesPerSec > 0) {
      response.bufferOutput = false;
      response.contentLength = bytes.length;
      if (shapeLagMs > 0) {
        await Future<void>.delayed(Duration(milliseconds: shapeLagMs));
      }
      var offset = min(512, bytes.length);
      response.add(bytes.sublist(0, offset));
      await response.flush();
      while (offset < bytes.length) {
        final end = min(offset + 4096, bytes.length);
        await _pace(name, end - offset, shapeBytesPerSec, first: offset <= 512);
        response.add(bytes.sublist(offset, end));
        await response.flush();
        offset = end;
      }
      return response.close();
    }
    response.add(bytes);
    return response.close();
  }
  // A live list of one piece, until it is asked to grow.
  if (path == '/young/grow') {
    _young = 2;
    return say(200, 'text/plain', 'grown');
  }
  if (path == '/young/list.m3u8') {
    return say(
      200,
      list,
      [
        '#EXTM3U',
        '#EXT-X-VERSION:3',
        '#EXT-X-TARGETDURATION:$_segmentSeconds',
        '#EXT-X-MEDIA-SEQUENCE:0',
        for (var i = 0; i < _young; i++) ...[
          '#EXTINF:$_segmentSeconds.0,',
          '/live/s${'$i'.padLeft(3, '0')}.ts',
        ],
        '',
      ].join('\n'),
    );
  }
  // Lists here, pieces and media lists there.
  if (path == '/away/master.m3u8') {
    return say(200, list, _master('$elsewhere/hls/'));
  }
  if (path == '/away/pieces/list.m3u8') {
    final own = await File('${media.path}/hls/high/list.m3u8').readAsString();
    return say(
      200,
      list,
      own.replaceAllMapped(
        RegExp(r'^s\d+\.ts$', multiLine: true),
        (m) => '$elsewhere/hls/high/${m[0]}',
      ),
    );
  }
  Future<String> read(String file) =>
      File('${media.path}/$file').readAsString();
  final mpd = _types['mpd']!;
  // The manifest with something changed, served from its own folder so that what it names is found.
  if (path == '/dash/text-gone.mpd') {
    return say(
      200,
      mpd,
      (await read('dash/manifest.mpd')).replaceFirst('es.vtt', 'gone.vtt'),
    );
  }
  // Two periods whose representations have the same ids and are not the same media: 8 s of one item, then the other.
  if (path == '/periods/manifest.mpd') {
    final inside = RegExp(r'<Period[^>]*>([\s\S]*)</Period>');
    Future<String> period(String id, int start, String folder) async =>
        '<Period id="$id" start="PT${start}S"><BaseURL>/$folder/</BaseURL>'
        '${inside.firstMatch(await read('$folder/manifest.mpd'))![1]}</Period>';
    final both =
        await period('first', 0, 'long') + await period('second', 8, 'dash');
    return say(
      200,
      mpd,
      (await read('long/manifest.mpd'))
          .replaceFirst(inside, both)
          .replaceFirst(
            RegExp(r'mediaPresentationDuration="[^"]*"'),
            'mediaPresentationDuration="PT20S"',
          ),
    );
  }
  if (path == '/dash/away.mpd' || path == '/dash/ticket.mpd') {
    final base = path == '/dash/away.mpd'
        ? '$elsewhere/dash/'
        : "/gone/a(1)/it's/TICKETabc/";
    return say(
      200,
      mpd,
      (await read('dash/manifest.mpd'))
          .replaceFirst('<Period', '<BaseURL>$base</BaseURL><Period'),
    );
  }
  if (path.startsWith('/dlive/') && path.endsWith('.mpd')) {
    // Of `behind.mpd` the server's clock is ten seconds behind this computer's, and the manifest says so.
    final behind = path == '/dlive/behind.mpd';
    final edge = behind || path == '/dlive/edge.mpd';
    final now = DateTime.now().toUtc().subtract(
      behind ? const Duration(seconds: 10) : Duration.zero,
    );
    final from = _manifestFrom ??= now.subtract(
      edge ? const Duration(milliseconds: 28500) : const Duration(seconds: 30),
    );
    var body = (await read('dlive/manifest.mpd'))
        .replaceFirst(
          'type="static"',
          'type="dynamic" availabilityStartTime="${from.toIso8601String()}" publishTime="${from.toIso8601String()}" '
              'minimumUpdatePeriod="PT2S" timeShiftBufferDepth="PT20S" suggestedPresentationDelay="PT6S"',
        )
        .replaceFirst(RegExp(r'\s+mediaPresentationDuration="[^"]*"'), '');
    // Pieces that may be asked for before they are whole: a manifest in parts.
    if (path == '/dlive/low.mpd' || edge) {
      final offset = edge ? '1.8' : '1.5';
      body = body.replaceAll(
        '<SegmentTemplate ',
        '<SegmentTemplate availabilityTimeOffset="$offset" availabilityTimeComplete="false" ',
      );
    }
    if (behind) {
      body = body.replaceFirst(
        '</MPD>',
        '<UTCTiming schemeIdUri="urn:mpeg:dash:utc:direct:2014" value="${now.toIso8601String()}"/></MPD>',
      );
    }
    if (path == '/dlive/location.mpd') {
      body = body.replaceFirst(
        '<Period',
        '<Location>$elsewhere/dlive/live.mpd</Location><Period',
      );
    }
    return say(200, mpd, body);
  }
  // `/parted/<near or far>/<pieces of the first segment>/...`: the channel that comes in pieces. `?ago=` on its
  // manifest: it was tuned that many seconds before it was first asked for.
  final parted = RegExp(r'^/parted/(near|far)/([1-4])/(.*)$').firstMatch(path);
  if (parted != null) {
    final late = _lateness[parted[1]]!;
    final first = int.parse(parted[2]!);
    final rest = parted[3]!;
    if (rest == 'live.mpd') {
      _partedFrom ??= DateTime.now().toUtc().subtract(
        Duration(seconds: int.parse(request.uri.queryParameters['ago'] ?? '0')),
      );
      // Answered once the first piece is there.
      final wait = _partedFrom!
          .add(
            Duration(
              milliseconds: _partMilliseconds + (late[0] * 1000).round(),
            ),
          )
          .difference(DateTime.now());
      if (wait > Duration.zero) await Future<void>.delayed(wait);
      return say(200, mpd, _partedManifest(first));
    }
    final segment = RegExp(r'^chunk-stream(\d)-(\d+)\.m4s$').firstMatch(rest);
    if (segment != null) {
      return _partedSegment(
        response,
        media,
        stream: int.parse(segment[1]!),
        number: int.parse(segment[2]!),
        first: first,
        late: late,
      );
    }
    path = '/parted/$rest';
  }
  if (path.startsWith('/tuned/')) {
    path = path.substring('/tuned'.length);
    if (path.endsWith('.mpd')) {
      await Future<void>.delayed(Duration(milliseconds: shapeLagMs));
      return say(
        200,
        mpd,
        _tuned(
          await read('dlive/manifest.mpd'),
          timeline: path == '/timeline.mpd',
          start: path == '/later.mpd' ? 100 : 0,
          delay: request.uri.queryParameters['delay'] ?? '4',
        ),
      );
    }
    // A piece is not there before it is made.
    final piece = RegExp(r'chunk-stream\d+-(\d+)\.m4s$').firstMatch(path);
    if (piece != null &&
        DateTime.now().toUtc().isBefore(
          (_tunedFrom ?? DateTime.now().toUtc()).add(
            Duration(seconds: _segmentSeconds * int.parse(piece[1]!)),
          ),
        )) {
      return say(404, 'text/plain', 'not made yet');
    }
    path = '/dlive$path';
  }
  // One piece alone is not there.
  if (path.startsWith('/hole/')) {
    path = path.substring('/hole'.length);
    if (RegExp(r'chunk-stream\d+-0*5\.m4s$').hasMatch(path)) {
      await Future<void>.delayed(const Duration(seconds: 1));
      return say(404, 'text/plain', 'no');
    }
  }
  // Two pieces in a row (4 to 8 s) are not there.
  if (path.startsWith('/holes/')) {
    path = path.substring('/holes'.length);
    if (RegExp(r'chunk-stream\d+-0*[34]\.m4s$').hasMatch(path)) {
      await Future<void>.delayed(const Duration(seconds: 1));
      return say(404, 'text/plain', 'no');
    }
  }
  // A list that says pieces are not there: its fifth (8 to 10 s), or its third and fourth (4 to 8 s).
  if (path == '/gapped/list.m3u8' || path == '/gapped/two.m3u8') {
    final gone = path == '/gapped/list.m3u8' ? const {5} : const {3, 4};
    var piece = 0;
    final own = await File('${media.path}/hls/high/list.m3u8').readAsString();
    return say(
      200,
      _types['m3u8']!,
      own.replaceAllMapped(
        RegExp(r'(#EXTINF:[^\n]*\n)([^\n]*)'),
        (m) => gone.contains(++piece)
            ? '#EXT-X-GAP\n${m[1]}gone.ts'
            : '${m[1]}/hls/high/${m[2]}',
      ),
    );
  }
  // A link dash.js can measure: it reads a piece's speed between the parts it arrives in, and a small one comes in one.
  var inTwo = false;
  if (path.startsWith('/near/')) {
    path = path.substring('/near'.length);
    inTwo = path.endsWith('.m4s');
  }
  // From the third piece on there is nothing, and the server takes a moment to say so.
  if (path.startsWith('/gap/')) {
    path = path.substring('/gap'.length);
    final piece = RegExp(r'chunk-stream\d+-(\d+)\.m4s$').firstMatch(path);
    if (piece != null && int.parse(piece[1]!) >= 3) {
      await Future<void>.delayed(const Duration(seconds: 1));
      return say(404, 'text/plain', 'no');
    }
  }
  if (path == '/enc/away.m3u8') {
    return say(
      200,
      list,
      (await read('enc/list.m3u8'))
          .replaceAll('KEYPLACE', '$elsewhere/enc/enc.key'),
    );
  }
  // A list that is slow to come.
  if (path == '/lag/list.m3u8') {
    await Future<void>.delayed(const Duration(milliseconds: 1500));
    final own = await read('hls/high/list.m3u8');
    return say(
      200,
      list,
      own.replaceAllMapped(
        RegExp(r'^s\d+\.ts$', multiLine: true),
        (m) => '/hls/high/${m[0]}',
      ),
    );
  }
  // What the element reads is no film, and whoever asks after it (with no range) is never answered.
  if (path == '/silent/film.mp4') {
    if (request.headers.value('range') == null) return;
    return say(200, 'video/mp4', 'this is no film');
  }
  if (path == '/stream/film') {
    response.headers.set('Content-Type', 'video/webm');
    response.add(await File('${media.path}/stream.webm').readAsBytes());
    return response.flush();
  }
  if (path.startsWith('/redirect/')) {
    response.statusCode = 302;
    response.headers.set(
      'Location',
      '$elsewhere/hls/high/${path.substring('/redirect/'.length)}',
    );
    return response.close();
  }
  if (path.startsWith('/moved/')) {
    response.statusCode = 302;
    response.headers.set(
      'Location',
      '$elsewhere/${path.substring('/moved/'.length)}',
    );
    return response.close();
  }
  if (path.contains('..')) return say(404, 'text/plain', 'no');
  final file = File('${media.path}$path');
  if (!await file.exists()) return say(404, 'text/plain', 'no');
  final length = await file.length();
  response.headers
    ..set(
      'Content-Type',
      _types[path.split('.').last] ?? 'application/octet-stream',
    )
    ..set('Accept-Ranges', 'bytes');
  var from = 0, to = length - 1;
  final range = RegExp(r'^bytes=(\d*)-(\d*)$')
      .firstMatch(request.headers.value('range') ?? '');
  if (range != null && range[1]!.isNotEmpty) {
    from = int.parse(range[1]!);
    if (range[2]!.isNotEmpty) to = int.parse(range[2]!).clamp(from, length - 1);
    response.statusCode = 206;
    response.headers.set('Content-Range', 'bytes $from-$to/$length');
  }
  response.contentLength = to - from + 1;
  final isMediaPiece =
      path.endsWith('.ts') ||
      (path.endsWith('.m4s') && !path.contains('init-stream'));
  if (shapeBytesPerSec > 0 && isMediaPiece) {
    response.bufferOutput = false;
    final data = (await file.readAsBytes()).sublist(from, to + 1);
    if (shapeLagMs > 0) {
      await Future<void>.delayed(Duration(milliseconds: shapeLagMs));
    }
    var offset = min(512, data.length);
    response.add(data.sublist(0, offset));
    await response.flush();
    while (offset < data.length) {
      final end = min(offset + 4096, data.length);
      await _pace(name, end - offset, shapeBytesPerSec, first: offset <= 512);
      response.add(data.sublist(offset, end));
      await response.flush();
      offset = end;
    }
    return response.close();
  }
  if (inTwo) {
    final half = (from + to + 1) ~/ 2;
    await response.addStream(file.openRead(from, half));
    await response.flush();
    await Future<void>.delayed(const Duration(milliseconds: 100));
    from = half;
  }
  await response.addStream(file.openRead(from, to + 1));
  return response.close();
}
