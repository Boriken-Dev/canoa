# caney_access

caney's sign-in flow over a host built on coqui-access: a `SignInBackend` that turns the host's replies into caney's answers. It sends
nothing itself and keeps no session: the app does both. The screen, the flow and their rules are caney's: `lib/src/sign_in/AGENTS.md`
there, "Sign-in flow".

An app names `caney` and `caney_access` by the same git url and `ref`, the second with `path: packages/caney_access`; with two refs pub
finds two caneys. It needs no dependency of its own on `coqui_access`; one that has it (for pairing) names the ref in this package's
`pubspec.yaml`.

## `package:caney_access/caney_access.dart`

Also all of `package:coqui_access/sign_in.dart`: `SignInRequest`, `SignInCall`, `SignInClient`, `SignInSend` and the replies. A host's
routes, what each body holds and which reply is which are that package's `AGENTS.md`.

```dart
typedef AccessSend = Future<Object?> Function(SignInRequest request, Future<void> givenUp);
final class AccessAppDone { const AccessAppDone([Object? data]); final Object? data; }   // `send` answers it: a sign-in the app made itself

class AccessSignIn extends SignInBackend {
  AccessSignIn({
    required Uri address,       // the server's, as the app knows it; http or https
    required AccessSend send,   // the app's requests: answers the decoded reply, throws when there is none
    required FutureOr<void> Function(Object? data) onDone,   // what the host sent with `done`, or null
    Set<SignInMethodKind>? kinds,   // what the app can do; when null, all but negotiate: coqui_access has no call for a ticket
    String? passwordLabel,          // on every offer: SignInOffer.passwordLabel and passwordTab
    String? passwordTab,
    Duration timeLimit = const Duration(seconds: 30),   // how long a request of the flow is waited for; a certificate's five minutes at least
  });
  SignInClient get client;      // for a step of the app's own
}
```

Use it as the `backend` of a `SignInFlow`. **One backend serves one sign-in at a time**: the flow that began last has it, and the one
before says its sign-in has ended. An app that wants two at once makes two backends, each with its own token; in a browser the
cookie is still one. Keep it in a `State`, not made in `build`: a new backend begins the flow again, and one made in `build` with an
`onDone` that rebuilds that widget loops without end. `README.md` has an example with `package:http`.

| the host's reply | what the flow gets |
| --- | --- |
| `done`, at any call | `onDone(data)`, awaited; then `SignInDone()`, and from `offer()` null |
| `more` | the offer: methods as sent (the flow leaves out those it does not know), `next`, `ends_in_s` as `endsIn`, `setup` (`allowed`, `administrator`, any other word none), `certificate` |
| `refused` | `SignInDenied(reason, ended:)`; with `again_in_s`, whatever the reason, `SignInHeld(seconds, reason:, ended:)`. `offer()` throws it. To `start_again`: as no reply |
| none | `SignInDenied('unreachable')`; `offer()` and `startAgain()` throw what `send` threw |
| not in shape | `SignInDenied('unreadable')`, which `offer()` throws; `startAgain()` reads no reply but a `refused` |

- **A `done` is the end of the sign-in.** While `onDone` runs nothing is offered or tried: every call waits, then answers that
  there is nothing to do (`offer()` null, a step `SignInDenied('ended')`), and no two `onDone`s run at once, so two people never
  cross.
- **Give `onDone` a time limit** yourself, or one that never ends leaves the screen busy; the backend cannot take back what a late
  one did. Keep only what came in time, in one assignment: `session = await read(data).timeout(const Duration(seconds: 10));`.
  `read` changes nothing itself, so what it answers late is dropped.
- **`onDone` that throws** signs nobody in, and its error goes no further (it may hold the data): catch and report inside it. A step
  throws a `StateError`, which the flow says as `strings.failed`, and the host is owed a `start_again` (below), so that nobody stays
  signed in there. `offer()` throws `SignInDenied('failed')` and ends nothing: the session was there before, and Try again asks anew.
- **No reply keeps the token**, and so does one that cannot be read: the same step can be tried again. That holds for whatever `send`
  throws, an `Error` too. **After `timeLimit` it does not**: the host is told `start_again`, and the next step begins again from the first.
- **A refusal of the app's own** ("this host is older than the app"): throw a `SignInDenied` or `SignInHeld` from `send`, or
  answer one. It is the call's answer, and `offer()` and `startAgain()` throw it. The host may have acted all the same, so after
  a step it is told `start_again` at once, which ends the sign-in that waits there too: where one waited, the step's answer has
  `ended: true`, and the flow begins again and says the reason. A refusal of the host's is passed on as its reply, never turned
  into a `SignInDenied`. To refuse without having asked the host, and end nothing, answer the reply itself:
  `{'kind': 'refused', 'reason': 'failed'}`.
- **Refuse nothing once `givenUp` has completed**: the host is then told `start_again`, which ends the session of whoever has
  signed in since.
- **A sign-in the app made itself** (a key typed in the password field, which the app checks): answer `AccessAppDone(data)`, not a
  `done` of your own making. `onDone` gets `data`. It set no session in the browser, so one that may be there is ended before this
  is kept. The request that checks it must set none.
- **One more try** after a refusal the app can mend (a host that takes no cookie from another origin): ask again inside `send` and
  answer the second reply. Both are under the one `timeLimit`; look at `givenUp` first, so that nothing is asked for a person who
  gave up:

  ```dart
  var gone = false;
  unawaited(givenUp.then((_) => gone = true));
  final reply = await post(request, givenUp);
  if (reply case {'kind': 'refused', 'reason': 'foreign_origin'} when !gone) return postForToken(request, givenUp);
  return reply;
  ```
- **Passkeys**: `passkeyChallenge()`, then the authenticator the flow has (`SignInFlow.passkeys`, or the platform's) with the host's options,
  then `passkey(response, handle:)`. A refusal at the first is the answer and asks nobody.
  - The request's `origin` is `PasskeyRequest.originOf(address)`, never anything of a reply. An `address` that is not the one a passkey
    was made for is refused by the host, or on the desktop by the authenticator.
  - Options that are not JSON, or that `PasskeyRequest.fromJson` refuses (an extension it does not leave out, a member it does not
    carry), are `unreadable`.
  - What the authenticator throws passes through, and the screen says it: `PasskeyCancelled` is `strings.passkeyCancelled`,
    `PasskeySiteRefused` (the host names a relying party that is not `address`'s site, or `address` can have no passkeys)
    `strings.passkeySite`, anything else `strings.failed`. A browser holds the site to its own page, and there another one is
    `strings.failed`.
- **A password with no account** (a later step after a passkey or a certificate, or a page loaded in the middle of one) is sent with no
  `name`: the host knows whose sign-in waits.
- **`client`**'s calls are coqui_access's own: they answer a `SignInReply`, `onDone` is not called for them, and they are not timed,
  given up or waited for. `client.startAgain()` leaves this backend's calls running: use `AccessSignIn.startAgain()`.
- `address` is an `http` or `https` address with a host, else an `ArgumentError` without it; a host in other letters is taken in its
  ASCII form.
- **Logs**: in a debug build one `debugPrint` line names a call and the kind of its fault (`AccessSignIn: code: no reply
  (TimeoutException)`), with the names of members a reply or options could not be read by, and never a value. No `toString` or error
  holds a password, code, key, token, challenge or the host's data.

## Calls given up

A flow gives its calls up when the step's time is up, for another backend, when it is gone, on "start again" and when a newer flow
takes the backend (`abandon()`, `startAgain()`); a request is also given up after `timeLimit`, and then reads as no reply. Then:

- **Nothing late is used**: a reply still out reaches neither `onDone` nor the client's token, a challenge is not shown to the device
  and a signed passkey is not sent.
- **`givenUp` completes**, and `send` must abort the request (`http.AbortableRequest(abortTrigger: givenUp)`, in `README.md`). In
  a browser, one left to run sets the host's cookie when it is answered, also after the next person has signed in. The app's requests then
  go out as the other person until `start_again` gets through, which ends the newer sign-in with it: an app that kept one and is
  refused later is signed out. Where only the head of such a reply arrives, nothing says so, and the next first question can sign the next
  person in as the one who gave up.
- **The host is owed a `start_again`** when a call that can sign in was given up (not the first question or a passkey's challenge,
  which sign nobody in), when such a call's `done` comes after all or `send` refuses it after all, when a step's `done` is not
  kept, at a step that `send` refuses, before a first question that follows a step with no reply or an unreadable one (the browser
  may hold its session all the same), and on `startAgain()`. It goes once no request of the flow is out, so no reply can follow
  it, with the waiting sign-in's `token` where the host gave one, also after the client has dropped its own. A `done` of the
  host's that a newer call gets meanwhile takes the debt away.
- **Until it gets through nothing else is asked, and no `done` is believed.** A `refused` reply to it has not got through. `send`
  must throw for any other answer that ended nothing (a 403 with a body of its own): whatever else it answers is taken as done.
  A host with nothing to end answers it as one carried out, never `refused` with `ended`.
  Each call first sends it again: the first screen says the
  server cannot be reached, with Try again, and a step says the same and stays. No call waits for ever: each request has `timeLimit`.
  With a `send` that ignores `givenUp`, the next question waits until the old request has ended or its limit has passed.
- **`startAgain()` leaves a kept sign-in's session alone**: after `onDone` has kept one, no `start_again` is sent until the host has
  asked for a sign-in again.

What a host does at `start_again` is coqui-access's
[`docs/sign-in.md`, "Starting again"](https://github.com/Boriken-Dev/coqui-access/blob/main/docs/sign-in.md#starting-again): it ends
the waiting sign-in and the session the request brings; where a signed-in person is asked again it keeps the session; a session
handed over in `done`'s data has nothing there to end. **A request the host has answered is not undone by aborting it**, and
`start_again` may never arrive, so a waiting sign-in expires by itself.

**Sign out before showing the flow again**, and only show it once the host confirmed the sign-out (caney's `SignOutFlow` is that
screen): the first `offer()` is answered `done` while the cookie stands. The sign-out is a request of the app's own:
`startAgain()` is none, as it leaves a kept sign-in's session alone.

## Tests

`flutter test` in this folder: over a stand-in host, call by call and as a whole `SignInFlow`, and over coqui-access's shared replies. `test/walk_test.dart` walks the sign-in at random;
`--dart-define=WALKS=20000` walks longer. In an app's widget test a `send` that never answers leaves a timer of `timeLimit` pending.
