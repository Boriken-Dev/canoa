// What the app's send says for itself: a refusal of its own, and a sign-in it made without the host.
import 'dart:async';

import 'package:caney/sign_in.dart';
import 'package:caney_access/caney_access.dart';
import 'package:flutter_test/flutter_test.dart';

import 'host.dart';

Matcher _denied(String reason, {bool ended = false}) => isA<SignInDenied>()
    .having((a) => a.reason, 'reason', reason)
    .having((a) => a.ended, 'ended', ended);

const _waitedTooLong = Duration(milliseconds: 30);

/// A host where nobody is signed in, and whose start_again answers.
Host _host() => Host()
  ..on[SignInCall.offer] = () {
    return more(['password']);
  }
  ..on[SignInCall.startAgain] = () {
    return null;
  };

void main() {
  group('a refusal thrown by send', () {
    const older = SignInDenied('older_node');

    test('is the answer of every call', () async {
      final host = _host();
      for (final call in [
        SignInCall.password,
        SignInCall.code,
        SignInCall.recoveryCode,
        SignInCall.certificate,
        SignInCall.accessKey,
        SignInCall.account,
        SignInCall.proxy,
        SignInCall.passkeyChallenge,
      ]) {
        host.on[call] = () => throw older;
      }
      final backend = Kept(host).backend;
      for (final answer in [
        backend.password('alice', 'x'),
        backend.code('1', recovery: false),
        backend.code('1', recovery: true),
        backend.certificate(),
        backend.accessKey('k'),
        backend.account('alice'),
        backend.proxy(),
        backend.passkey(Device()),
      ]) {
        expect(await answer, same(older));
      }
    });

    test('with a wait is that wait', () async {
      const held = SignInHeld(30, reason: 'busy');
      final host = _host()..on[SignInCall.password] = () => throw held;
      expect(await Kept(host).backend.password('alice', 'x'), same(held));
    });

    test('is thrown by the first question and by startAgain', () async {
      final host = _host()
        ..on[SignInCall.offer] = () {
          throw older;
        }
        ..on[SignInCall.startAgain] = () {
          throw older;
        };
      final backend = Kept(host).backend;
      await expectLater(backend.offer(), throwsA(same(older)));
      await expectLater(backend.startAgain(), throwsA(same(older)));
    });

    // The app had a reply to refuse, so the browser may have had its cookie.
    test(
      'after its request was given up is answered with start_again',
      () async {
        final late_ = Completer<Object?>();
        final host = _host()
          ..on[SignInCall.password] = () {
            return late_.future;
          };
        final backend = AccessSignIn(
          address: address,
          send: host.send,
          onDone: (_) {},
          timeLimit: const Duration(milliseconds: 30),
        );
        await backend.password('alice', 'x');
        await pumpEventQueue();
        expect(host.calls, ['password', 'start_again']);
        late_.completeError(older);
        await pumpEventQueue();
        expect(host.calls, ['password', 'start_again', 'start_again']);
      },
    );

    test(
      'at a step leaves the host owed a start_again, as no reply does',
      () async {
        final host = _host()..on[SignInCall.password] = () => throw older;
        final backend = Kept(host).backend;
        await backend.password('alice', 'x');
        await backend.offer();
        expect(host.calls, ['password', 'start_again', 'offer']);
      },
    );

    // A reload would forget what is owed, so it does not wait for the next question.
    test('at a step is answered with start_again at once', () async {
      final host = _host()
        ..on[SignInCall.password] = () {
          throw older;
        }
        ..on[SignInCall.passkeyChallenge] = () {
          throw older;
        };
      final backend = Kept(host).backend;
      await backend.passkey(Device());
      await pumpEventQueue();
      expect(host.calls, ['passkey_challenge']);
      await backend.password('alice', 'x');
      await pumpEventQueue();
      expect(host.calls, ['passkey_challenge', 'password', 'start_again']);
    });

    test('of the start_again owed before a step sends no second', () async {
      final slow = Completer<Object?>();
      final host = _host()
        ..on[SignInCall.password] = () {
          return slow.future;
        }
        ..on[SignInCall.startAgain] = () {
          throw older;
        };
      final backend = Kept(host).backend;
      unawaited(backend.password('alice', 'x'));
      await pumpEventQueue();
      backend.abandon();
      slow.complete(more(['totp'], next: true));
      await pumpEventQueue();
      expect(host.calls, ['password', 'start_again']);
      expect(await backend.accessKey('k'), same(older));
      await pumpEventQueue();
      expect(host.calls, ['password', 'start_again', 'start_again']);
    });
  });

  // `AccessAppDone` is answered, so a refusal may be answered too.
  group('a refusal answered by send is as one thrown', () {
    const older = SignInDenied('older_node');
    const held = SignInHeld(30, reason: 'busy');

    for (final Object refusal in [older, held]) {
      test('${refusal.runtimeType}', () async {
        final host = _host()
          ..on[SignInCall.password] = () {
            return refusal;
          }
          ..on[SignInCall.passkeyChallenge] = () {
            return refusal;
          }
          ..on[SignInCall.offer] = () {
            return refusal;
          };
        final backend = Kept(host).backend;
        expect(await backend.password('alice', 'x'), same(refusal));
        await pumpEventQueue();
        expect(host.calls, ['password', 'start_again']);
        expect(await backend.passkey(Device()), same(refusal));
        await expectLater(backend.offer(), throwsA(same(refusal)));
        await expectLater(backend.client.offer(), throwsA(same(refusal)));
        host.on[SignInCall.startAgain] = () {
          return refusal;
        };
        await expectLater(backend.startAgain(), throwsA(same(refusal)));
      });
    }

    test('after its request was given up', () async {
      final late_ = Completer<Object?>();
      final host = _host()
        ..on[SignInCall.password] = () {
          return late_.future;
        };
      final backend = AccessSignIn(
        address: address,
        send: host.send,
        onDone: (_) {},
        timeLimit: _waitedTooLong,
      );
      await backend.password('alice', 'x');
      await pumpEventQueue();
      late_.complete(older);
      await pumpEventQueue();
      expect(host.calls, ['password', 'start_again', 'start_again']);
    });
  });

  group('a sign-in the app made itself', () {
    test('is kept as a done is, and reads as signed in', () async {
      final session = Object();
      final host = _host()
        ..on[SignInCall.password] = () => AccessAppDone(session);
      final kept = Kept(host);
      expect(await kept.backend.password('', 'ck_key'), isA<SignInDone>());
      expect(kept.kept, [same(session)]);
    });

    test(
      'at the first question too, and for a step of the app\'s own',
      () async {
        final host = Host()
          ..on[SignInCall.offer] = () => const AccessAppDone(7);
        final kept = Kept(host);
        expect(await kept.backend.offer(), isNull);
        expect(kept.kept, [7]);
        expect(
          await kept.backend.client.offer(),
          isA<SignInReplyDone>().having((r) => r.data, 'data', 7),
        );
      },
    );

    // The host's done brings a cookie that takes the place of any other; the app's own brings none.
    test(
      'after a step without a reply is kept only once the host was told',
      () async {
        final events = <String>[];
        final host = _host()
          ..on[SignInCall.password] = () {
            throw StateError('lost');
          }
          ..on[SignInCall.accessKey] = () {
            return const AccessAppDone('key');
          }
          ..on[SignInCall.startAgain] = () {
            events.add('start_again');
            return null;
          };
        final kept = Kept(host)..before = () => events.add('onDone');
        await kept.backend.password('alice', 'x');
        expect(await kept.backend.accessKey('k'), isA<SignInDone>());
        expect(events, ['start_again', 'onDone']);
      },
    );

    test('is not kept while the host cannot be told', () async {
      final host = _host()
        ..on[SignInCall.password] = () {
          throw StateError('lost');
        }
        ..on[SignInCall.accessKey] = () {
          return const AccessAppDone('key');
        }
        ..on[SignInCall.startAgain] = () {
          throw StateError('lost');
        };
      final kept = Kept(host);
      await kept.backend.password('alice', 'x');
      expect(await kept.backend.accessKey('k'), _denied('unreachable'));
      expect(kept.kept, isEmpty);
    });

    test('takes no debt away that another left', () async {
      final slow = Completer<Object?>();
      var fail = true;
      final host = _host()
        ..on[SignInCall.password] = () {
          return slow.future;
        }
        ..on[SignInCall.accessKey] = () {
          return const AccessAppDone('key');
        }
        ..on[SignInCall.startAgain] = () {
          if (fail) throw StateError('lost');
          return null;
        };
      final kept = Kept(host);
      unawaited(kept.backend.password('alice', 'x'));
      await pumpEventQueue();
      kept.backend.abandon();
      slow.complete(more(['totp'], next: true));
      await pumpEventQueue();
      expect(await kept.backend.accessKey('k'), _denied('unreachable'));
      fail = false;
      expect(await kept.backend.accessKey('k'), isA<SignInDone>());
      expect(kept.kept, ['key']);
    });

    test(
      'at a passkey\'s challenge too is kept only once the host was told',
      () async {
        final events = <String>[];
        final host = _host()
          ..on[SignInCall.password] = () {
            throw StateError('lost');
          }
          ..on[SignInCall.passkeyChallenge] = () {
            return const AccessAppDone('key');
          }
          ..on[SignInCall.startAgain] = () {
            events.add('start_again');
            return null;
          };
        final kept = Kept(host)..before = () => events.add('onDone');
        await kept.backend.password('alice', 'x');
        expect(await kept.backend.passkey(Device()), isA<SignInDone>());
        expect(events, ['start_again', 'onDone']);
      },
    );

    for (final (name, call, step) in [
      (
        'an access key',
        SignInCall.accessKey,
        (AccessSignIn b) => b.accessKey('k'),
      ),
      (
        'a passkey\'s challenge',
        SignInCall.passkeyChallenge,
        (AccessSignIn b) => b.passkey(Device()),
      ),
    ]) {
      test('to $name, given up as the host is told, is not kept', () async {
        final told = Completer<Object?>();
        final host = _host()
          ..on[SignInCall.password] = () {
            throw StateError('lost');
          }
          ..on[call] = () {
            return const AccessAppDone('key');
          }
          ..on[SignInCall.startAgain] = () {
            return told.future;
          };
        final kept = Kept(host);
        await kept.backend.password('alice', 'x');
        final answer = step(kept.backend);
        await pumpEventQueue();
        expect(host.calls.last, 'start_again');
        kept.backend.abandon();
        told.complete(null);
        expect(await answer, _denied('ended', ended: true));
        expect(kept.kept, isEmpty);
      });
    }

    // What is owed for the request went with its time limit: a second would end the next person's session.
    test('that comes after its time limit owes the host nothing', () async {
      final late_ = Completer<Object?>();
      final host = _host()
        ..on[SignInCall.accessKey] = () {
          return late_.future;
        };
      final kept = <Object?>[];
      final backend = AccessSignIn(
        address: address,
        send: host.send,
        onDone: kept.add,
        timeLimit: _waitedTooLong,
      );
      await backend.accessKey('k');
      await pumpEventQueue();
      expect(host.calls, ['access_key', 'start_again']);
      late_.complete(const AccessAppDone('key'));
      await pumpEventQueue();
      expect(host.calls, ['access_key', 'start_again']);
      expect(kept, isEmpty);
    });
  });

  test(
    'a step given up as the host is told of the one before is not sent',
    () async {
      final slow = Completer<Object?>();
      final told = Completer<Object?>();
      final host = _host()
        ..on[SignInCall.password] = () {
          return slow.future;
        }
        ..on[SignInCall.accessKey] = () {
          return done('session');
        }
        ..on[SignInCall.startAgain] = () {
          return told.future;
        };
      final backend = Kept(host).backend;
      unawaited(backend.password('alice', 'x'));
      await pumpEventQueue();
      backend.abandon();
      slow.complete(more(['totp'], next: true));
      await pumpEventQueue();
      final answer = backend.accessKey('k');
      await pumpEventQueue();
      backend.abandon();
      told.complete(null);
      expect(await answer, _denied('ended', ended: true));
      expect(host.calls, ['password', 'start_again']);
    },
  );

  // coqui-access's client drops its token before it sends the end, and at a `done`.
  group('start_again names the waiting sign-in', () {
    ({Host host, AccessSignIn backend, List<Object?> named}) waiting() {
      final named = <Object?>[];
      final host = _host();
      host
        ..on[SignInCall.password] = () {
          return more(['totp'], next: true, token: 'w1');
        }
        ..on[SignInCall.startAgain] = () {
          named.add(host.last['token']);
          return null;
        };
      return (host: host, backend: Kept(host).backend, named: named);
    }

    test('after a sign-in of the app\'s own', () async {
      final (:host, :backend, :named) = waiting();
      host
        ..on[SignInCall.code] = () {
          throw StateError('lost');
        }
        ..on[SignInCall.accessKey] = () {
          return const AccessAppDone('key');
        };
      await backend.password('alice', 'x');
      await backend.code('1', recovery: false);
      await backend.accessKey('k');
      expect(named, ['w1']);
    });

    test('again when the first telling did not get through', () async {
      final (:host, :backend, :named) = waiting();
      var fail = true;
      host.on[SignInCall.startAgain] = () {
        named.add(host.last['token']);
        if (fail) throw StateError('lost');
        return null;
      };
      await backend.password('alice', 'x');
      await expectLater(backend.startAgain(), throwsStateError);
      fail = false;
      await backend.startAgain();
      expect(named, ['w1', 'w1']);
    });

    test('and none once nothing waits', () async {
      final (:host, :backend, :named) = waiting();
      await backend.password('alice', 'x');
      await backend.startAgain();
      await backend.startAgain();
      expect(named, ['w1', null]);
      // A first step offered says that none waits, and so does a done.
      await backend.password('alice', 'x');
      await backend.offer();
      await backend.startAgain();
      host.on[SignInCall.code] = () => done();
      await backend.password('alice', 'x');
      await backend.code('1', recovery: false);
      await backend.offer();
      await backend.startAgain();
      expect(named, ['w1', null, null, null]);
    });
  });
}
