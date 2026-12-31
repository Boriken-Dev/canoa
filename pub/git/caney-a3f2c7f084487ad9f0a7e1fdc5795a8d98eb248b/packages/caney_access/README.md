# caney_access

[caney](https://github.com/Boriken-Dev/caney)'s sign-in flow over a host built on
[coqui-access](https://github.com/Boriken-Dev/coqui-access). `AccessSignIn` is the `SignInBackend`: it makes the calls, turns each
reply into the flow's answer and holds the waiting sign-in's token. The app sends the requests and keeps the session.

Sign out first, and show the flow only once the host confirmed it: the flow's first question is answered "signed in" while the
browser's session cookie stands. caney's `SignOutFlow` is the screen until then, with your own sign-out request: `startAgain()`
leaves a kept session standing.

`AGENTS.md` has the whole interface.

## Use

Name `caney` and `caney_access` by the same git url and `ref`:

```yaml
dependencies:
  caney:
    git:
      url: https://github.com/Boriken-Dev/caney.git
      ref: <commit>
  caney_access:
    git:
      url: https://github.com/Boriken-Dev/caney.git
      ref: <commit>
      path: packages/caney_access
```

```dart
SignInFlow(
  backend: backend,                  // one AccessSignIn, kept in a State: a new one begins again
  brand: const SignInBrand(name: 'My app'),
  onSignedIn: () => openTheApp(),    // after the session was kept
)
```

An example alone, with [`package:http`](https://pub.dev/packages/http) 1.5 or later: this package sends nothing itself and does not
depend on it. The path of each call is the host's.

```dart
import 'dart:convert';

import 'package:caney_access/caney_access.dart';
import 'package:http/http.dart' as http;

/// [server] ends in a slash. [keep] stores what the host sends with `done`, such as a session token.
AccessSignIn signInTo(
  Uri server,
  http.Client requests,
  Future<void> Function(Object? data) keep,
) => AccessSignIn(
  address: server,
  onDone: keep,
  send: (request, givenUp) async {
    // Aborted when nobody waits for it, or after AccessSignIn's time limit: in a browser its answer would still set the
    // host's cookie.
    final post =
        http.AbortableRequest(
            'POST',
            server.resolve('sign-in/${request.call}'),
            abortTrigger: givenUp,
          )
          ..headers['content-type'] = 'application/json'
          ..body = jsonEncode(request.body);
    final reply = await http.Response.fromStream(await requests.send(post));
    final ok = reply.statusCode ~/ 100 == 2;
    // The end of a sign-in has gone through only with a 2xx, or a 401: there was nothing to end. Anything else throws,
    // and the backend tells the host again.
    if (request.call == SignInCall.startAgain) {
      if (reply.statusCode == 401) return null;
      if (!ok) throw http.ClientException('status ${reply.statusCode}');
    }
    // A reply with nothing in it says what `null` says.
    if (ok && reply.bodyBytes.isEmpty) return null;
    // A refusal is a reply too, whatever its status: the body says which it is.
    // What throws here reads as a server not reached, a reply of another shape as one that cannot be read.
    final answer = jsonDecode(utf8.decode(reply.bodyBytes));
    // While the host restarts, a proxy before it answers 502 or 503 of its own: throw, as for no reply.
    if (reply.statusCode >= 500 && (answer is! Map || answer['kind'] is! String)) {
      throw http.ClientException('status ${reply.statusCode}');
    }
    return answer;
  },
);
```

A host with another route for `start_again` (a DELETE of the session, say): send that in its place inside `send`, and keep its
rule: `null` for a 2xx or a 401, a throw for anything else. Only a `refused` reply to it is read, as not gone through.
