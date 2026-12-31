# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- Without `kinds`, `AccessSignIn` does every kind but `negotiate`: `coqui_access` has no call for a computer's ticket, so an
  offered one is left out.
- `AccessSignIn`: caney's `SignInBackend` over a host built on coqui-access, with the app's own requests. What comes with `done` is kept before the flow hears of it, and meanwhile nothing else is asked; a sign-in the host ended starts again; a passkey is asked for the site of the server's address; a reply that cannot be read is `unreadable`.
- A `SignInDenied` or `SignInHeld` thrown or answered by `send` is the call's answer, and after a step the host is told
  `start_again` at once, which ends a sign-in that waits: the answer then has `ended: true`. `AccessAppDone` answers a sign-in the app made itself.
- `start_again` carries the waiting sign-in's `token`, where the host gave one.
- A call that is given up, or not answered within `timeLimit` (30 seconds unless said; a certificate five minutes at least, as a person picks it meanwhile), completes its request's `givenUp` (`AccessSend`), for the app to abort it. An answer nobody waits for keeps nothing.
- Where a call that can sign in was given up, or a step's sign-in was not kept, the host is told `start_again`, and until that gets through, which a `refused` reply to it does not, nothing else is asked. A sign-in that was kept is not ended so.
