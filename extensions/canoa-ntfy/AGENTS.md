# `canoa-ntfy` — API header

Header-file-style reference for `canoa-ntfy`: Canoa's phone push notifier, a `notifier` Guatiao provider that posts each notice to a [ntfy](https://ntfy.sh)-style server and takes the person's answer to an approval back, so it can be used without reading its source. It ships inside the package and is self-contained. Development documentation lives with the source at <https://github.com/Boriken-Dev/canoa>.

MSRV Rust 1.89. Version `0.0.0-alpha.0`, not published (`publish = false`). `#![forbid(unsafe_code)]`. Depends on `canoa` (features `notifier`, `network`), `batey-net`, `coqui-acp-api`, `guatiao`, `guatiao-intake`, `serde_json`, `ureq` and `url`. The `standin` feature adds `httparse`.

What a host loads is `library` (below). It is off until a `[notifications.notifiers.NAME]` entry names the provider, and it is stateless: every call is handed the entry's settings, so the host keeps the token as a secret.

## Exports

```rust
pub const LIBRARY: &str = "canoa-ntfy";      // the name `library` is registered under
pub const DEFAULT_SERVER: &str;              // https://ntfy.sh
pub const REPLY_INFIX: &str = "-r-";         // between the topic and the nonce in the topic an answer is posted to

/// What a host links: handed to `Registry::register_local`.
pub fn library(host: guatiao::library::Host) -> Option<LibraryParts>;   // Ntfy

pub struct Ntfy;                             // a `notifier`, id "ntfy": `send`, `reply`, `withdraw`; `replies: true`
```

With `--features standin`:

```rust
pub mod standin {
    pub struct Standin;                      // a ntfy-style server on loopback, stopped on drop
    impl Standin {
        pub fn start() -> Self;              // takes any request
        pub fn requiring(token: &str) -> Self;   // answers 401 to a request without `Authorization: Bearer TOKEN`
        pub fn url(&self) -> String;         // http://127.0.0.1:PORT
        pub fn published(&self) -> Vec<Published>;       // notices posted as JSON at the root
        pub fn deleted(&self) -> Vec<(String, String)>;  // (topic, id) of each notice deleted
        pub fn answer(&self, topic: &str, text: &str);   // what a phone's button does
        pub fn refuse(&self, status: u16);   // every request is answered with `status` from now on
    }
    pub struct Published { pub topic: String, pub body: serde_json::Value, pub authorization: Option<String> }
}
```

## Settings

The entry's `settings`, as the provider's schema says (the host checks them against it; `token` is a secret the host keeps as `notifiers/NAME/token`):

| key | default | meaning |
| --- | --- | --- |
| `server` | `https://ntfy.sh` | an `http` or `https` address with no login, query or fragment |
| `topic` | required | 1 to 64 letters, digits, `-` and `_`; with replies at most 29, since the answer topic adds 35 |
| `token` | none | sent as `Authorization: Bearer`; a space or control character is refused |
| `page` | none | the `http` or `https` address, with no login, of the host's web page as the phone reaches it |
| `redact` | `false` | the server is sent the brand's name and the event's id, never a session title or an agent |
| `timeout_seconds` | 10 | at least 1, for `send` and `withdraw` |

## Behavior

- **`send`** posts a JSON publish to the server's root: `topic`, `title`, `message` (the notice's own, or under `redact` the brand's name and the event's id with `_` as a space), `priority` (low 2, normal 3, high 4). HTTP 401 and 403 are `Auth`, other statuses outside 2xx `Rejected`, an unreachable server `Unavailable`; none of them names the token. A notice with `actions` must carry a `reply` nonce of 16 to 64 letters and digits: it adds one `http` action for each (at most three) that POSTs `{"action": ID, "nonce": NONCE}` to `SERVER/TOPIC-r-NONCE` and clears the notification, and the `Delivery` has `replies: true`. The delivery's id is JSON, `{"id": the server's id of the notice, "reply": the answer topic}`.
- A notice with `open` (a query the host gives for what it is about, as `ask=a12` for an ask left for the person) and an entry with `page` is published with ntfy's `click` set to `page` with that query added, so a tap opens it on the web page. Such a notice has no buttons of its own, and `click` carries that URL even when `redact = true` (so the server learns the configured `page` address and the ask id, never any ask title, details, choices or thread text).
- **`reply`** reads `SERVER/TOPIC-r-NONCE/json?since=all` for at most `wait_ms` and answers the first `message` event whose body is JSON carrying the same nonce as the topic. A post to the topic without the nonce, or not JSON, is ignored: the topic's name alone is not enough to answer in the person's name. It always lasts as long as it was asked to when there is no answer.
- **`withdraw`** sends `DELETE SERVER/TOPIC/ID`; a server that has forgotten the notice (404) is not an error.

## Gotchas

- A notice passes through the server: anyone who can read the topic reads it. The page of a notifier says so; a token, a topic nobody guesses and `redact` keep it narrower.
- The answer topic is not protected by the token: the phone's button posts without it, so on a server that denies anonymous writes an approval's buttons are refused. Allow writes to `*-r-*` topics, or answer in the window.
- An answer is trusted only through the nonce, which is 128 random bits made by the host for one request and present only in the notice's actions and the topic name.

## Spanish

`pub fn texts() -> canoa::texts::Texts` is the notifier's title, help and every field's title and description in Spanish, keyed by the English text; the host merges it with the other crates' tables, and a test of this crate fails when a text the notifier describes has no word.
