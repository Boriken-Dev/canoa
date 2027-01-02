// Every reply of coqui-access's shared cases, as the host writes them: what each is to caney.
import 'dart:convert';

import 'package:caney/sign_in.dart';
import 'package:caney_access/caney_access.dart';
import 'package:flutter_test/flutter_test.dart';

import 'host.dart';

/// coqui-access, bindings/dart/coqui_access/test/sign_in_cases.json.
const _cases = r'''
{
  "answers": [
    {
      "name": "the first question: what to show",
      "reply": {
        "certificate": false,
        "kind": "more",
        "methods": [
          "password",
          "certificate"
        ],
        "next": false
      }
    },
    {
      "name": "signed in already",
      "reply": {
        "kind": "done"
      }
    },
    {
      "name": "signed in, with the host's own data",
      "reply": {
        "data": {
          "kind": "not_the_answer's",
          "session": "host-session",
          "ticket": {
            "for": [
              "a",
              "b"
            ],
            "n": 7,
            "ratio": 0.5,
            "yes": true
          }
        },
        "kind": "done"
      }
    },
    {
      "name": "signed in, with data that is no map",
      "reply": {
        "data": [
          "one",
          2
        ],
        "kind": "done"
      }
    },
    {
      "name": "a password passed: a code is asked",
      "reply": {
        "ends_in_s": 300,
        "kind": "more",
        "methods": [
          "totp",
          "recovery_code"
        ],
        "next": true,
        "token": "0123456789abcdef0123456789abcdef.AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
      }
    },
    {
      "name": "a page loaded again: the waiting step, with no token",
      "reply": {
        "ends_in_s": 120,
        "kind": "more",
        "methods": [
          "totp"
        ],
        "next": true
      }
    },
    {
      "name": "no seconds left",
      "reply": {
        "ends_in_s": 0,
        "kind": "more",
        "methods": [
          "totp"
        ],
        "next": true,
        "token": "0123456789abcdef0123456789abcdef.AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
      }
    },
    {
      "name": "a code to set up now",
      "reply": {
        "ends_in_s": 60,
        "kind": "more",
        "methods": [
          "totp"
        ],
        "next": true,
        "setup": "allowed"
      }
    },
    {
      "name": "a code somebody else must set up",
      "reply": {
        "ends_in_s": 60,
        "kind": "more",
        "methods": [
          "totp"
        ],
        "next": true,
        "setup": "administrator"
      }
    },
    {
      "name": "a method id nobody knows",
      "reply": {
        "kind": "more",
        "methods": [
          "password",
          "retina_scan"
        ],
        "next": false
      }
    },
    {
      "name": "nothing to offer",
      "reply": {
        "kind": "more",
        "methods": [],
        "next": false
      }
    },
    {
      "name": "refused: failed",
      "reply": {
        "ended": false,
        "kind": "refused",
        "reason": "failed"
      }
    },
    {
      "name": "refused: ended",
      "reply": {
        "ended": true,
        "kind": "refused",
        "reason": "ended"
      }
    },
    {
      "name": "refused: not_offered",
      "reply": {
        "ended": false,
        "kind": "refused",
        "reason": "not_offered"
      }
    },
    {
      "name": "refused: too_many_attempts",
      "reply": {
        "ended": false,
        "kind": "refused",
        "reason": "too_many_attempts"
      }
    },
    {
      "name": "refused: unavailable",
      "reply": {
        "ended": false,
        "kind": "refused",
        "reason": "unavailable"
      }
    },
    {
      "name": "refused: no_certificate",
      "reply": {
        "ended": false,
        "kind": "refused",
        "reason": "no_certificate"
      }
    },
    {
      "name": "refused: certificate_expired",
      "reply": {
        "ended": false,
        "kind": "refused",
        "reason": "certificate_expired"
      }
    },
    {
      "name": "refused: certificate_not_enrolled",
      "reply": {
        "ended": false,
        "kind": "refused",
        "reason": "certificate_not_enrolled"
      }
    },
    {
      "name": "refused: disabled",
      "reply": {
        "ended": false,
        "kind": "refused",
        "reason": "disabled"
      }
    },
    {
      "name": "refused: a word of the host's own",
      "reply": {
        "ended": false,
        "kind": "refused",
        "reason": "banned_by_the_host"
      }
    },
    {
      "name": "refused: a busy server says when",
      "reply": {
        "again_in_s": 30,
        "ended": false,
        "kind": "refused",
        "reason": "unavailable"
      }
    },
    {
      "name": "refused: the last try spent, and a wait",
      "reply": {
        "again_in_s": 60,
        "ended": true,
        "kind": "refused",
        "reason": "too_many_attempts"
      }
    },
    {
      "name": "refused: no seconds to wait",
      "reply": {
        "again_in_s": 0,
        "ended": false,
        "kind": "refused",
        "reason": "too_many_attempts"
      }
    }
  ],
  "challenges": [
    {
      "name": "a challenge with a handle",
      "reply": {
        "handle": "kept-by-the-host",
        "options": "{\"challenge\":\"AAAA\",\"rpId\":\"host.example\",\"allowCredentials\":[],\"userVerification\":\"required\",\"extensions\":{\"x-unknown\":[1,2]},\"somethingNew\":true}"
      }
    },
    {
      "name": "a challenge with no handle",
      "reply": {
        "options": "{\"challenge\":\"AAAA\",\"rpId\":\"host.example\",\"allowCredentials\":[],\"userVerification\":\"required\",\"extensions\":{\"x-unknown\":[1,2]},\"somethingNew\":true}"
      }
    }
  ]
}
''';

typedef Case = Map<String, Object?>;

List<Case> _of(String group) =>
    ((jsonDecode(_cases) as Case)[group]! as List).cast<Case>();

/// What [reply] answers a code with, and what was kept.
Future<(SignInAnswer, List<Object?>)> _answered(Object? reply) async {
  final host = Host()..on[SignInCall.code] = () => reply;
  final kept = Kept(host);
  return (await kept.backend.code('123456', recovery: false), kept.kept);
}

void main() {
  test('every answer is read as its kind, with what it carries', () async {
    final kinds = <String>{};
    for (final c in _of('answers')) {
      final reply = c['reply']! as Case;
      final name = c['name']! as String;
      final (answer, kept) = await _answered(reply);
      kinds.add(reply['kind']! as String);
      final againInS = reply['again_in_s'] as int?;
      switch (reply['kind']) {
        case 'done':
          expect(answer, isA<SignInDone>(), reason: name);
          expect(kept, [reply['data']], reason: name);
        case 'more':
          final offer = (answer as SignInMore).offer;
          expect(offer.methods, reply['methods'], reason: name);
          expect(offer.next, reply['next'], reason: name);
          expect(offer.endsIn?.inSeconds, reply['ends_in_s'], reason: name);
          expect(offer.setup?.name, reply['setup'], reason: name);
          expect(offer.certificate, reply['certificate'], reason: name);
        case 'refused' when againInS != null:
          final held = answer as SignInHeld;
          expect(held.seconds, againInS, reason: name);
          expect(held.reason, reply['reason'], reason: name);
          expect(held.ended, reply['ended'], reason: name);
        case 'refused':
          final denied = answer as SignInDenied;
          expect(denied.reason, reply['reason'], reason: name);
          expect(denied.ended, reply['ended'], reason: name);
      }
      if (reply['kind'] != 'done') expect(kept, isEmpty, reason: name);
    }
    expect(kinds, {'done', 'more', 'refused'});
  });

  test('a challenge with members this app cannot carry asks nobody', () async {
    for (final c in _of('challenges')) {
      final host = Host()..on[SignInCall.passkeyChallenge] = () => c['reply'];
      final device = Device();
      final answer = await Kept(host).backend.passkey(device);
      expect(
        (answer as SignInDenied).reason,
        'unreadable',
        reason: '${c['name']}',
      );
      expect(device.requests, isEmpty);
    }
  });

  test(
    'the same without them is signed, with the handle it came with',
    () async {
      for (final c in _of('challenges')) {
        final reply = {...c['reply']! as Case};
        final options = jsonDecode(reply['options']! as String) as Case
          ..remove('extensions')
          ..remove('somethingNew');
        reply['options'] = jsonEncode(options);
        final host = Host()
          ..on[SignInCall.passkeyChallenge] = (() => reply)
          ..on[SignInCall.passkey] = done;
        expect(await Kept(host).backend.passkey(Device()), isA<SignInDone>());
        expect(host.last['handle'], reply['handle'], reason: '${c['name']}');
      }
    },
  );
}
