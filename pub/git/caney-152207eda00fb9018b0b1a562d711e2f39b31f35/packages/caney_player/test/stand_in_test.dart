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
    player
      ..show(PlayerState(phase: PlayerPhase.playing, way: _way))
      ..at(const Duration(seconds: 3))
      ..says(['hola']);
    expect(heard, [
      PlayerPhase.playing,
      const Duration(seconds: 3),
      ['hola'],
    ]);
  });
}

Matcher _names(String what) => isA<StateError>().having(
  (error) => error.message,
  'message',
  contains(what),
);
