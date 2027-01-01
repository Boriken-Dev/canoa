// What `tool/browser_test/now_playing.mjs` asks of the playback page (`?playback`): `NowPlaying` shown with every key or one,
// its positions, and which keys were pressed, read back through `window.probeNowPlaying`.
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';
import 'dart:typed_data';

import 'package:caney/caney.dart';

final _pressed = <String>[];

/// Puts `window.probeNowPlaying` in the page.
void probeNowPlaying() {
  globalContext['probeNowPlaying'] = JSObject()
    ..['available'] = (() => NowPlaying.available.toJS).toJS
    // [keys] is 'all' or 'play'; [picture] a colour of the picture of bytes, or an address.
    ..['show'] = ((JSString title, JSString keys, JSString picture) {
      NowPlaying.show(
        PlayingInfo(
          title: title.toDart,
          artist: 'An artist',
          collection: 'A collection',
          pictures: [_picture(picture.toDart)],
        ),
        keys.toDart == 'all' ? _all() : PlayingKeys(play: () => _say('play')),
      );
    }).toJS
    // A length below zero is no length.
    ..['position'] =
        ((JSNumber at, JSNumber length, JSNumber rate, JSBoolean playing) {
          Duration seconds(double of) =>
              Duration(microseconds: (of * 1e6).round());
          NowPlaying.position(
            at: seconds(at.toDartDouble),
            length: length.toDartDouble < 0
                ? null
                : seconds(length.toDartDouble),
            rate: rate.toDartDouble,
            playing: playing.toDart,
          );
        }).toJS
    ..['clear'] = (() => NowPlaying.clear()).toJS
    ..['pressed'] = (() => jsonEncode(_pressed).toJS).toJS;
}

void _say(String what) => _pressed.add(what);

PlayingKeys _all() => PlayingKeys(
  play: () => _say('play'),
  pause: () => _say('pause'),
  stop: () => _say('stop'),
  next: () => _say('next'),
  previous: () => _say('previous'),
  skip: (by) => _say('skip ${by.inSeconds}'),
  skipBack: const Duration(seconds: 7),
  skipForward: const Duration(seconds: 30),
  seek: (to) => _say('seek ${to.inMilliseconds}'),
);

// The same bytes for the same colour, as an app that keeps its cover art would give.
final _pictures = <String, Uint8List>{};

PlayingPicture _picture(String which) => which.startsWith('http')
    ? PlayingPicture.address(Uri.parse(which))
    : PlayingPicture.bytes(
        _pictures.putIfAbsent(
          which,
          () => utf8.encode(
            '<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96"><rect width="96" height="96" fill="$which"/></svg>',
          ),
        ),
        type: 'image/svg+xml',
      );
