import 'package:caney_player/caney_player.dart';
import 'package:caney_player/testing.dart';
import 'package:flutter_test/flutter_test.dart';

final _way = PlayerWay(
  name: 'film',
  address: Uri.parse('http://media.example/film.mp4'),
  packaging: Packaging.file,
);

void main() {
  test('under flutter test nothing of the platform answers', () {
    expect(AppPlayer.new, throwsA(_names('StandInPlayer')));
    expect(
      () => AppPlayer.plays(Packaging.hls, null),
      throwsA(_names('StandInPlayer')),
    );
    expect(
      () => AppPlayer.use(Packaging.hls),
      throwsA(_names('StandInPlayer')),
    );
  });

  test('nothing is fetched ahead under flutter test, and nothing thrown', () {
    expect(AppPlayer.prepare(Packaging.values), completes);
  });

  test('standIn answers, until what it handed back is called', () async {
    final player = StandInPlayer();
    addTearDown(
      standIn(
        plays: (packaging, codecs) => codecs == 'x' ? Plays.no : Plays.yes,
        use: (packaging) => const PackagingUse(reads: true, readsParts: true),
        player: () => player,
      ),
    );
    expect(AppPlayer(patience: const Duration(seconds: 1)), same(player));
    expect(await AppPlayer.plays(Packaging.hls, 'x'), Plays.no);
    expect(await AppPlayer.plays(Packaging.hls, null), Plays.yes);
    expect(AppPlayer.use(Packaging.hls).readsParts, isTrue);
  });

  test('and no longer in the next', () {
    expect(AppPlayer.new, throwsStateError);
  });

  test('calling it gives all three back to the platform', () {
    final takeAway = standIn(
      plays: (packaging, codecs) => Plays.yes,
      use: (packaging) => const PackagingUse(reads: true, readsParts: true),
      player: StandInPlayer.new,
    );
    takeAway();
    expect(AppPlayer.new, throwsStateError);
    expect(() => AppPlayer.plays(Packaging.hls, null), throwsStateError);
    expect(() => AppPlayer.use(Packaging.hls), throwsStateError);
  });

  test('a stand-in says where it is this moment as a test sets it', () {
    final player = StandInPlayer();
    player.at(const Duration(seconds: 2));
    expect(player.positionNow, const Duration(seconds: 2));
    player.positionNow = const Duration(milliseconds: 2100);
    expect(player.positionNow, const Duration(milliseconds: 2100));
    expect(player.position.value, const Duration(seconds: 2));
  });

  test('a stand-in keeps what was asked and shows what a test sets', () async {
    final player = StandInPlayer();
    expect(
      await player.open(
        [_way],
        start: const Duration(seconds: 5),
        paused: true,
        subtitles: const TrackChoice.language('es'),
      ),
      _way,
    );
    await player.seek(const Duration(seconds: 2));
    await player.pause();
    await player.dispose();
    await player.dispose();
    expect(player.asked, [
      'open film start 0:00:05.000000 paused subtitles TrackChoice.language(es)',
      'seek 0:00:02.000000',
      'pause',
      'dispose',
    ]);
  });

  test('a stand-in tells its listeners what a test sets', () {
    final player = StandInPlayer();
    addTearDown(player.dispose);
    final heard = <Object>[];
    player.state.addListener(() => heard.add(player.state.value.phase));
    player.position.addListener(() => heard.add(player.position.value));
    player.subtitles.addListener(() => heard.add(player.subtitles.value));
    player.pictureThere.addListener(() => heard.add(player.pictureThere.value));
    expect(player.pictureThere.value, isFalse);
    player
      ..show(PlayerState(phase: PlayerPhase.playing, way: _way))
      ..at(const Duration(seconds: 3))
      ..says(['hola'])
      ..pictured(true);
    expect(heard, [
      PlayerPhase.playing,
      const Duration(seconds: 3),
      ['hola'],
      true,
    ]);
  });

  test('a stand-in keeps the size it was asked to begin at', () async {
    final player = StandInPlayer();
    addTearDown(player.dispose);
    await player.open([_way], beginAtBitsPerSecond: 3000000);
    expect(player.asked, ['open film begin at 3000000']);
  });

  test("a stand-in says of the system's full screen what a test sets", () {
    final player = StandInPlayer();
    addTearDown(player.dispose);
    expect(player.pictureFullscreen.value, isNull);
    player.fullscreened(false);
    expect(player.pictureFullscreen.value, isFalse);
    player.requestPictureFullscreen(true);
    expect(player.asked, ['requestPictureFullscreen true']);
  });

  test('a stand-in answers linkTo for the origin given to linkOf', () {
    final player = StandInPlayer();
    addTearDown(player.dispose);
    final media = Uri.parse('http://media.example/hls/list.m3u8');
    expect(player.linkTo(media), isNull);

    final link = PlayerLink(
      lag: const Duration(milliseconds: 60),
      bitsPerSecond: 5e6,
      measured: DateTime.utc(2026, 12, 29),
    );
    player.linkOf(Uri.parse('http://media.example'), link);
    expect(player.linkTo(media), link);
    expect(player.linkTo(Uri.parse('http://MEDIA.example:80/other')), link);
    expect(player.linkTo(Uri.parse('http://other.example/x')), isNull);

    player.linkOf(media, null);
    expect(player.linkTo(media), isNull);
  });
}

Matcher _names(String what) => isA<StateError>().having(
  (error) => error.message,
  'message',
  contains(what),
);
