# canoa-mail-sdk (JavaScript) — API header

The JavaScript SDK of the kinds `canoa-mail` defines, `mail_backend` and its `mailbox`, on top of `canoa-sdk`: write a backend, or call
the ones the host loaded. ES modules, Node 22 or later or Guatiao's QuickJS source; `private`, not published. Imports only `guatiao*` and
its own files by relative path; `src/canoa.js` is the one file that names where canoa-sdk's modules are (`services.js`, `slots.js`, `host.js`, `reach.js`); every base class extends canoa-sdk's `CanoaProvider`, so a slot's `host()`, `env()` and lookups use the reach the call was lent. `src/kinds.js`, `kinds.d.ts`,
`providers.js`, `consumers.js` and `models.d.ts` are written from `include/canoa-mail.kinds.json` and `include/canoa-mail.schemas.json` by
`bindings/js/canoa-sdk/tools/write_extension_sdk.mjs extensions/canoa-mail` (`--check` says whether they are current); `helpers.js`,
`index.js`, `canoa.js` and `package.json` are written by hand.

## Writing a backend

```js
import { MailBackend, Mailbox, authRefused } from '<this SDK>/src/index.js';

class Imap extends MailBackend {          // a provider of `mail_backend`
  describe() {}                           // BackendInfo: id (1-32 [a-z0-9_]), title, description?, no_secret_state?, schema?, form?
  validate(request) {}                    // request: settings (JSON text), has_secret -> { needs_secret, state?, details, check_urls }
  open(request) {}                         // request: settings (JSON text), secret?, timeout_secs -> a Mailbox
}
class Session extends Mailbox {           // an object, not a provider: a required slot refuses with Unsupported until implemented
  folders() {} search(query) {} read(id) {} findByMessageId(messageId) {} summaries(ids) {} thread(summary) {} draft(draft) {} change(ids, change) {}
  // sendMessage(message) is left unfilled unless defined: the host runs the kind's default, "this backend cannot send"
}
```

A manifest (`type = "js"`, `kinds = ["mail_backend"]`) names the module and a `paths` with this SDK's `src` and canoa-sdk's, and the
`[host.extensions.NAME.source_settings]` that loads it lists `include/canoa-mail.kinds.json` in `kinds`: the JavaScript source knows the
host's own kinds and no others, and refuses a provider of a kind it was not told. The models are plain
data (`models.d.ts`: `Summary`, `Message`, `Folder`, `Query`, `Page`, `Draft`, `Change`, ...). A sign-in that fails is `throw authRefused('why')`,
a server that cannot be reached `throw unreachable('why')`, settings that do not fit `BadValue`.

## Calling the backends the host loaded

```js
import { MailBackendClient, host } from '<this SDK>/src/index.js';

const here = host();                              // uses the reach lent to the slot call in progress
here.providersOf(MailBackendClient);              // -> [LoadedProvider]: key, available(), client()
const backend = here.service('mail', MailBackendClient);   // a service an extension declares
backend.describe(); backend.validate({ settings: '{}', has_secret: false }); const box = backend.open({ settings: '{}', timeout_secs: 30 });
box.folders(); box.search({ text: 'lunch', limit: 10 }); box.sendMessage({});   // Unsupported when the backend does not send
```

Every method of a client is the kind's slot by its JavaScript name, minus the lent reach (the one lent to the call in progress is given); answers are plain data; `open`
answers a `MailboxClient`, which has `destroy()`.

## Helpers

`WELL_KNOWN_FOLDERS`, `FOLDER_*`, `wellKnown(name)`, `findFolder(folders, named)` (`BadValue` for none or an ambiguous name), `plainSubject(subject)`,
`isValidId(word)`, `AUTH_REFUSED_PREFIX`, `authRefused(why)`, `unreachable(why)`: what `canoa_mail::mail_backend` ships beside the kinds.
