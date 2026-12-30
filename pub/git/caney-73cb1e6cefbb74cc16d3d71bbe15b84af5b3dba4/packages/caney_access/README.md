# caney_access

[caney](https://github.com/Boriken-Dev/caney)'s sign-in flow over a host built on
[coqui-access](https://github.com/Boriken-Dev/coqui-access). `AccessSignIn` is the `SignInBackend`: it makes the calls, turns each
reply into the flow's answer and holds the waiting sign-in's token. The app sends the requests and keeps the session.

Sign out first, and show the flow only once the host confirmed it: the flow's first question is answered "signed in" while the
browser's session cookie stands.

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
    // A refusal is a reply too, whatever its status: the body says which it is.
    // What throws here reads as a server not reached, a reply of another shape as one that cannot be read.
    return jsonDecode(utf8.decode(reply.bodyBytes));
  },
);
```
