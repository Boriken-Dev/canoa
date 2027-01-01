# The portal

`{{ program }} portal` is the web app for a machine several people use. Each person signs in with their account on that machine and gets
a `{{ program }}` host of their own, started as them, in their home: their agents, their settings, their sessions and their files are
theirs alone. Nothing of one person's is reachable from another's.

It is built with the `portal` feature (Unix only; it links the system's PAM library) and runs behind a proxy that speaks TLS.

```text
browser ──HTTPS──> proxy ──HTTP over a Unix socket──> {{ program }} portal ──socket──> {{ program }} serve --portal   (as the person, in their home)
```

## What the portal does

- **Signs people in** through an ordered list of coqui-access authenticators (`authenticators`, see [Signing in](#signing-in)).
  By default that is the operating system's accounts alone, through the `system` provider: PAM checks the password under a
  service of its own and NSS says who the account is, so accounts from SSSD or LDAP are there too. Whatever method signs
  someone in, it ends at an account of the operating system, and that account must pass the same checks: a name that does not
  match `[A-Za-z_][A-Za-z0-9._-]{0,31}` is refused before anything is asked, and so are root and any account below `min_uid`.
  **Name the groups** that may sign in (`groups`): with none, every account on the machine that has a password can ask for a
  host, and a host is a process that runs as that account. A method adds a way in, never a person.
- **Limits failed sign-ins** before any provider is asked, for every method, in one step that also counts the try, so tries made together cannot all pass.
  The count is coqui-access's sign-in throttle, kept in the portal's memory. By one method, an address (an IPv6 one by its
  /64) may fail `max_failures_per_pair` times for one account and `max_failures_per_address` times in all inside
  `failure_window_seconds`; a certificate or a passkey, which names no account, `max_failures_per_pair` times from one address;
  an IPv6 /48 50 times; every browser whose address is not known shares one budget of `max_failures_per_address`. Past any of
  them the try is refused with 429. An account that has failed `slow_after_user_failures` times from anywhere makes each
  further try wait `slow_seconds` longer for each failure from that one on, at most thirty times as long; it is never refused
  for failures from elsewhere, so nobody shuts another person out. More than 64 tries waiting at
  once are answered 503 at once and not counted. The times count in whole seconds. A failure of the accounts themselves (the
  directory is down) counts too; a success takes its own count back. Every failed
  sign-in is answered no sooner than `failure_floor_seconds` after it began, so its time does not tell an account that exists
  from one that does not, as long as the difference is shorter than the floor: set it above the slowest a directory answers.
- **Keeps the browser signed in** with one cookie, `__Host-canoa`: `HttpOnly`, `Secure`, `SameSite=Strict`, `Path=/`, no
  `Domain`. The token is never in a page's script or a response body, and only its digest is kept, in the portal's own database
  (`database`, below), so a restart of the portal signs nobody out. What a session stands on is asked again at each use, after a
  restart too: the account by its name and user id, the code, passkey or pinned certificate it was signed in with, even when that
  went while the portal was stopped. An account keeps at most `max_sessions_per_user` sessions; the one unused longest goes. A sign-in, a sign-out, a pairing and a channel need the request's `Origin`
  to be this site's own scheme and host, and `/{{ config_file }}`, which starts a host, refuses a browser that says it is a
  cross-site request. Every answer sends `Referrer-Policy: same-origin`, since a browser posts `Origin: null` from a page
  that sends no referrer.
- **Starts the person's host** when they first use it, through an instance controller (by default the template unit
  `{{ program }}@NAME.service`, as that account), and **stops it** after `idle_seconds` with no channel open and the host
  itself saying it is idle: a host that is running a turn, a terminal, a program or a session the person left going is
  busy, and is not stopped for having no channel. At most `max_hosts` run at once. The account is looked up again each time a host is
  wanted: one that was removed or renamed since the sign-in loses its sessions. A host that is slow to answer delays only its
  own person.
- **Introduces the browser's own key to that host.** The host still proves itself to the browser and the browser to the host by
  key, through the portal, which relays each message (at most `max_message_bytes`) without opening it: a sign-in is not a
  pairing. The portal pings each channel every `ping_seconds` (20) so a proxy that cuts a silent connection keeps it, and closes
  one that has answered none of two pings in a row.
- **Serves the web app** from `site` to signed-in browsers only.

The portal never reads a person's files and holds no key of theirs. But **its account can start a host as any account the
unit and the helper or polkit rule allow, and so can reach the host of every person allowed to sign in**: whoever takes over
the portal's process takes the same reach. Treat that account as the most sensitive on the machine and harden it as
below; the layers that keep it from starting a host for anyone outside the sign-in groups, root or a system account are the
host's own check (decisive), the root helper and the portal's own sign-in.

### What the limits do and do not protect

The limits keep one browser from guessing quickly. They do not keep an account from being locked in the directory: guesses from
many addresses add up in the directory's own count. Size `max_failures_per_pair`, `slow_after_user_failures` and the window below
the directory's lockout threshold and observation window (on a domain, read them from its password policy before turning the
portal on), and watch the log for sign-ins refused for their failures.

**Measure the failure floor.** `failure_floor_seconds` (default 2) hides how long a directory takes to answer only if it is
longer than the slowest answer. Before turning the portal on, time wrong passwords through the PAM service for an account that
exists and for one that does not, many times each (`pamtester {{ program }} NAME authenticate`, or a loop over `su`), and set the floor
above the slowest, with margin: the default was not measured against your directory. A directory that sometimes takes longer
than the floor shows through those answers.

## Signing in

`authenticators` lists the providers, in order. Each is a coqui-access provider and the configuration it is built from, checked
against the provider's own schema when the portal starts:

```toml
authenticators = [
  { provider = "coqui_access_system" },
  { provider = "coqui_access_password", library = "/opt/{{ program }}/libcoqui_access_password_plugin.so",
    config = { source = { file = { path = "/var/lib/{{ program }}-portal/passwords.toml", format = "toml" } } } },
  { provider = "coqui_access_mtls", library = "/opt/{{ program }}/libcoqui_access_mtls_plugin.so", enrol = true,
    config = { trust = "pinned", source = { file = { path = "/var/lib/{{ program }}-portal/certificates.toml", format = "toml" } } } },
]
```

- `coqui_access_system` is built in. For the keys it leaves out (`pam_service`, `account_check`, `min_uid`,
  `groups`) it takes the portal's own settings, so the default list, `[{ provider = "coqui_access_system" }]`, signs in as the portal always has.
- Any other provider is a Guatiao library, named by `library` (an absolute path; the portal's account must be able to read
  it). The portal runs its code, so it refuses a library unless the file and every directory above it belong to root and no
  group or other can write them; `libraries_any_owner = true` lifts that, with a warning in the log at every start. The
  providers of
  [coqui-access](https://github.com/Boriken-Dev/coqui-access) are `coqui-access-password-plugin`, `coqui-access-mtls-plugin`
  and the others there; build them with `cargo build --release -p coqui-access-mtls-plugin`.
- Each credential goes to the providers that take it, in list order. A name and a password go to those that take a password:
  a provider that answers `Unknown` passes the credential on, one that answers `Invalid` ends the try. The system provider
  answers `Unknown` for a name it does not admit and `Invalid` for a wrong password. `coqui_access_password` answers `Unknown`
  for a name its file does not hold and `Invalid` for a wrong password of one it does, so in either order the providers
  after it are asked about the other names. A client certificate goes to those that take a request. A provider that takes
  bearer keys (`coqui_access_key`) is left out with a note in the log: a key is not a sign-in for the page.
- A provider answers with who the credential belongs to. The portal then asks the operating system's directory for that
  account under `min_uid` and `groups`, and PAM whether it may sign in now (`account_check`, see
  [the PAM service](#the-pam-service)); a name no operating-system account has, an account outside the groups, or one PAM refuses
  (expired, a password to change, outside its hours) is refused like a wrong password. A password file or a certificate table can therefore name an operating-system account and nothing else.
- The throttle and the failure floor above apply to every method, and a wrong password, an unknown account and an account the
  portal does not admit all read the same.
- **Trusting a CA.** `trust = "ca"` believes every certificate the CA signed that passes the provider's `subject` and `san`
  globs, and **does not check revocation**: a certificate that was revoked signs in until it expires. Whenever a CA is trusted,
  limit it with those globs (`san = ["upn:*@corp.example"]`, say) and give the matcher a rule bound to the same realm, so a
  certificate of the CA for another purpose or another realm is nobody here. The provider `coqui_access_proxy` is refused when
  the portal starts: it believes a certificate a header carries, whatever the proxy checked.
- A certificate provider that names no account itself (a CA-trusted certificate with no `account` picks) answers by the
  certificate's claims, and the portal's **matcher** ties them to an account in a directory: the directory, not the
  certificate, decides the account and its groups. The rules are tried in order and each renders a template over the claims
  (`san.upn`, `san.email`, `subject.cn`, ...). The defaults are the UPN as a name, then the email address as an email; the
  subject's common name is whatever the issuer let the holder type, so it is not among them. The account found is then admitted
  by the operating system under `min_uid` and `groups` like any other. Exactly one account is a match; more than one, or none,
  is refused like a wrong certificate, through the throttle and the floor, and the log says which without quoting the claims:

  ```toml
  # corp.example's UPNs are account names there: alice@corp.example signs in as alice. `local` strips a realm, so it names
  # the one it strips; another realm's alice is nobody here.
  matcher = [
    { by = "name", template = "{san.upn|local}", domain = "corp.example" },
  ]
  ```

  When the account name is only the end of a claim, `last:<c>` takes what follows the last `<c>`, and the rule lists the
  issuers it believes, each written as the certificate's `issuer.dn`:

  ```toml
  # CN=Staff/alice, issued by Example CA, signs in as alice.
  matcher = [
    { by = "name", template = "{subject.cn|last:/}", issuer = ["CN=Example CA"] },
  ]
  ```

  A rule with `local` and no `domain`, or with `last` and no `issuer`, stops the portal from starting. A UPN or email with more than one `@` makes no candidate for
  a rule that strips or takes the realm (the matcher's own rule, for every rule): the realm is the part after the last, and
  what remains of two would be a name that holds an `@`. The matcher looks the account up among the operating system's
  accounts, which answer `name`, `email` and `id` lookups, and the portal then admits that account under `min_uid` and `groups`.
  **There is no directory setting yet:** a directory that searches (LDAP) names a person by its distinguished name, not by the
  numeric user id the operating system's account has, so a match there could not be told to be the same account; until a
  provider gives the user id, the matcher asks the system's accounts only. Only a certificate that arrived on the proxy's
  socket reaches the matcher at all. Pin certificates (`trust = "pinned"`) to skip it.

`GET /portal/methods` (no cookie needed) answers `{"methods": ["password", "certificate", "passkey"]}`: the ways in the sign-in
policy (below) allows this connection, among the ones this portal has. The certificate method is listed only on the proxy's
socket. The sign-in is the app's own screen, which the portal does not render: the app reads this list, shows each way in as a
tab (a password form, a button for the certificate the browser or the system chose, a passkey button), posts the form to
`POST /portal/login` and reads the answer by its status and its headers (below). The sign-in address, `GET /portal/login`, and every
file of the app are given to anyone, so the app can draw the screen with no session; what is a person's own (the host's list,
pairing, channels, the account and the portal's own pages) still needs one. A browser with no script cannot sign in, as it cannot run
the app.

The screen is caney's sign-in flow over a backend of the app's own that speaks to these endpoints, so it behaves as every product
of the family does. It asks `GET /portal/session` (a session means nothing to ask) and then `GET /portal/methods`, and shows what
that offers: the tabs, a later step that opens at its code field with the account not asked again, a notice that a code may be set
up (a button to the setup page when the person may, a line naming the administrator when not), a certificate left out of the
tabs when the request carried none (unless nothing else is offered), and a passkey left out where the device has none. A sign-in
that waits counts `ends_in_s` from the moment its offer arrived; when it is up, and when a try answers `sign-in-ended` or finds the
sign-in gone because the last try was used, the screen goes back to the first step and says why in plain words, and "Start again"
posts `method=cancel` and asks for the first step. A portal that does not answer is told apart from a refusal: the offer's panel
says it cannot reach the server and offers to try again, and a step that gets no answer keeps the step and what was typed, and says
the same. Once a session holds, the app opens the address the person asked for when it is a page of the portal's own origin and not
one of the portal's own pages, else the site's start; an Office dialog's address is followed only on the portal's own origin. The
words are caney's where they say the same, in English and Spanish, and the app's own for what the portal tells beyond them: a
certificate the browser did not send (check the card, restart the browser), one that could not be read, a busy portal and a request
from another origin.

### What the app reads of an answer

A try at `POST /portal/login` (and `POST /portal/passkey`) that is refused or cannot be made says why in the header
`Portal-Refusal`, one word of a closed set; the app words each in the person's own language, so no answer carries a sentence to read.
The status tells the rest: `303` signed in (or on to the next step), `400` a request the app should not make, `401` refused, `403`
not offered here, `429` too many tries (with `Retry-After`), `503` busy or not available.

| `Portal-Refusal` | Status | Meaning |
| --- | --- | --- |
| `credentials` | `401` | A password was refused, or the account is none the portal admits: the same word for both |
| `certificate-refused` | `401` | The certificate was not accepted |
| `certificate-absent` | `401` | The browser sent no certificate (not counted) |
| `certificate-unreadable` | `401` | The proxy forwarded a certificate that cannot be read: its header sent twice, over 16 KiB, with more than 8 certificates or one that does not parse |
| `certificate-expired` | `401` | The certificate is past its validity dates |
| `certificate-unpinned` | `401` | The certificate is pinned to no account |
| `certificate-no-account` | `401` | The certificate is trusted and no account goes by any name in it |
| `certificate-several-accounts` | `401` | The certificate is trusted and more than one account goes by the names in it |
| `certificate-account-differs` | `401` | The directory's account for the certificate and the system's account of that name have different user ids |
| `code-wrong` | `401` | A one-time or recovery code was not accepted, or the account's tries are used |
| `passkey-refused` | `401`, `404` | A passkey was not accepted, or the account has none to ask for |
| `sign-in-ended` | `401` | A sign-in that had passed a step ran out of time or tries |
| `too-many-attempts` | `429` | Too many failures, or too many passkey challenges waiting; `Retry-After` says for how long |
| `busy` | `503` | Every sign-in slot is taken, or the pending ones: try again in a moment |
| `unavailable` | `503` | The accounts, the policy or the passkey provider could not be asked |
| `method-not-offered` | `403` | The sign-in policy does not offer that method here; nothing was asked or counted |
| `origin` | `403` | The request did not come from the portal's own page |

Beside it, `Portal-Reason` names the same refusal in coqui-access's shared words (`coqui_access_signin::Refusal`): `failed`
for `credentials`, `certificate-refused`, `certificate-unreadable`, `certificate-several-accounts`, `certificate-account-differs`,
`code-wrong` and `passkey-refused`; `no_certificate`, `certificate_expired`, `certificate_not_enrolled` (`certificate-unpinned` and
`certificate-no-account`), `ended`, `too_many_attempts`, `unavailable` (`busy`
too) and `not_offered`. `origin` has none. `Retry-After` on a `429` is the seconds until the limit that refused the try lets one
through again, if nobody tries before; for a limit that counts other people's tries (a network's, the visitors' of unknown
address) it is the whole `failure_window_seconds`, so that it tells nobody when others tried.

A refused certificate try whose certificate can be read also carries `Portal-Certificate`: that certificate's subject, at most 200
characters, percent-encoded as UTF-8. The app shows it under the reason, so a person with several certificates sees which one the
browser sent.

`GET /portal/methods` answers coqui-access's `Offered`, with `step` beside it: `{"methods": [...], "next": false}` at the first
step, and for a sign-in that waits `{"step": "next", "methods": [...], "next": true, "ends_in_s": SECONDS}`, with `"setup":
"allowed"` or `"administrator"` (as `Portal-Setup` below says `link` or `administrator`) and, on the proxy's socket,
`"certificate": true` or `false` for whether the request carried a certificate. A sign-in that has used its tries, or ended, is
answered as the first step.

`GET /portal/methods` with the pending cookie also says whether the second step may set a one-time code up, in the header
`Portal-Setup`: `link` (the person may, at `/portal/factor`) or `administrator` (an administrator does); the header is absent when there
is nothing to say. A sign-in made for the Office dialog ends with `303 /office/dialog.html#done=STRING` for a page that posted the
form; to the app's own request, which cannot read where a redirect goes, it answers `200` with `Portal-Handoff: /office/dialog.html#done=STRING`.
A password sign-in through the proxy whose certificate the account does not use yet ends the same way: `303 /portal/certificate` for a
page that posted the form, and, to the app's own request, `200` with `Portal-Offer: certificate`, which the app shows as a choice
between pinning the certificate (opening `/portal/certificate`) and going on to the site.
The same header answers `POST /portal/handoff` (below) with the address a second browser goes on at.

### Signing in by certificate

The browser's certificate reaches the portal only in a header the proxy sets, and only on the proxy's socket: `certificate_header`
(default `x-client-cert`) carries it as base64 of the DER, leaf first, several certificates separated by commas (what HAProxy's
`ssl_c_der,base64` sends), or as PEM (what nginx sends, below), told apart by the value with no setting. A request with the
header twice, a header over 16 KiB as sent, bad encoding, more than eight certificates or one certificate of the chain that does
not parse is refused as `certificate-unreadable`, and the person is told to restart the browser and choose the certificate again;
an empty header is no certificate (`certificate-absent`, not counted). The portal hands the chain to
the providers that take a request as a transport would after verifying the key, and the **provider** decides whether to trust
it: `coqui_access_mtls` pins certificates by their SHA-256 fingerprint (`trust = "pinned"`), accepts those a CA signed
(`"ca"`, which needs the chain, so the proxy must forward the intermediates) or either (`"pinned-or-ca"`). Then the account is
looked up as for a password.

The answer says why a certificate try failed when that is no secret. A try that carried **no certificate** (the browser
chose none: Chrome and Edge remember a choice, "none" included, until the browser is restarted) is answered with
`Portal-Refusal: certificate-absent`, which the app words as a notice to check that the card is inserted and to restart the browser;
it is not counted by the throttle and no provider is asked, so a person cannot lock themselves out by clicking again. An
**expired** certificate and one **pinned to no account** each have their own reason, still count as failures, and name no account.
So does one a provider trusts that leads to **no account**, to **more than one**, or to a directory account that is **not the
system's** of that name; the last two are for an administrator to put right. The log says which it was, never the certificate.

A pinned certificate is refused once it is past its validity dates, whatever the provider says. With `trust = "ca"` or
`"pinned-or-ca"`, always set the provider's `san` or `subject` globs to the names your CA issues for people, and issue those
certificates with the `clientAuth` extended key usage only: a CA with no restriction signs for anyone who can get a certificate
from it, and the provider reads the account's name from the certificate's fields.

`coqui_access_proxy` is not a certificate sign-in here: it trusts whatever the proxy forwarded and checks no CA, which is right
behind a proxy that verified the certificate and wrong behind one that does not.

**Enrolling a certificate.** With `enrol = true` on the certificate provider, a person who signed in **by password** and whose
request carries a certificate that is pinned to no one is taken to `/portal/certificate`, which shows the certificate's subject
and SHA-256 fingerprint and **Use this certificate to sign in**. Confirming pins the fingerprint to their account in the
provider's own store (its account kind), under the portal's state directory, never in the person's home; after that the
certificate alone signs them in. The same page shows whether a certificate is pinned to the account and **Remove it**. The rules:

- Pinning needs the password. The session that pinned it must have been signed in by password at most `enrol_seconds` ago
  (default 600) **with this same certificate on that request**; for any other certificate, or any other session (one a
  certificate opened, or a stolen cookie presenting its own certificate), the form asks for the password again, which goes
  through the sign-in throttle. A sign-in of a password and a certificate step counts the password only when its request
  carried the certificate step's own certificate. A session a certificate opened can remove a pin.
- A certificate pinned to another account cannot be enrolled, an expired one is never pinned, and a pin an administrator
  disabled cannot be replaced or removed from the page. Enrolling is one write to the provider: the account's pins become this
  one alone.
- The pin records whose it is: the account's user id and name (`1000:alice`, the record's owner). A pin made for another owner
  (the account was deleted and made again under the same name, or the user id was given to another name) is not the account's
  and signs no one in; the person may pin again, which replaces it. A pin that says nothing of whose it is signs no one in, and
  neither the person nor the page can replace or remove it: `{{ program }} portal certificates remove NAME` does.
- Sessions a certificate opened end when the pin they used is removed or replaced. Every pin and removal is logged at `warn` with
  the certificate's fingerprint and the browser's address. A session is marked with the certificate of its certificate step,
  also when a password came first from a request that carried another certificate or none.
- When a certificate step passes, the portal asks whether that certificate is pinned by its fingerprint and keeps the answer
  with the sign-in; when the pins cannot be read then, the step is answered `503` and nobody is signed in. A session so pinned is
  asked again at each use, after a restart too, and ends when its pin is removed, disabled or replaced, also while the portal was
  stopped. A certificate the provider accepted otherwise (a CA under `"ca"` or `"pinned-or-ca"`, or a pin of its key) has no pin
  of its fingerprint to ask about: its session stands until it ends, the person signs out, or a pin of the account is changed
  from the page, which ends the account's certificate sessions.
- An account has one pinned certificate: enrolling another replaces it, which is how a renewed card is re-enrolled. A key is
  pinned only through the certificate's fingerprint (`coqui_access_mtls` offers no public-key pin), so a renewed certificate
  with the same key has to be enrolled again.
- Every unknown fingerprint a certificate sign-in presents is also written to the provider's waiting list (a file beside the
  table, bounded by the provider's own limits, recorded against the browser's address), which an administrator can read and
  accept. Never accept a waiting entry on its say-so: first compare its fingerprint, out of band, with the one the person
  reads from their own certificate. An entry is not the person's.
- Pin only what the person confirmed on the page: the subject is whatever the certificate's maker wrote.

**What the proxies must do** for the certificate method, when an HAProxy terminates the public TLS and nginx on the
portal's machine forwards to the portal's socket:

1. HAProxy **asks** for a client certificate and does not judge it. On the `bind` line of the frontend for the portal's name:
   `ssl crt PUBLIC.pem ca-file ANY-CA.pem verify optional ca-ignore-err all crt-ignore-err all`. `ca-file` must exist for
   `verify optional` to be accepted; its contents decide nothing here, since the portal pins certificates itself. HAProxy still
   makes the browser prove it holds the certificate's key during the handshake, which is what the portal relies on. A browser
   with no certificate connects normally and signs in by password.
2. HAProxy sets the header on the forwarded request, and first removes any the browser sent:

   ```text
   http-request del-header X-Client-Cert
   http-request set-header X-Client-Cert %[ssl_c_der,base64] if { ssl_c_used }
   ```

   `ssl_c_der` is the leaf only, as DER, and `base64` writes it on one line: one of the encodings the portal reads (base64
   DER, leaf first, several separated by commas; or PEM, below). No CA is named anywhere in HAProxy's decision; pinned trust therefore needs nothing else of it.
3. nginx passes the header to the portal only from HAProxy, and drops it from anyone else. The `map` goes in the `http`
   context (a `conf.d` file); every `location` that proxies to the portal sets **all** the proxy headers (see the sample
   under "The proxy" below, which has `X-Client-Cert` in it).

   ```nginx
   map $realip_remote_addr $canoa_client_cert {
       HAPROXY_ADDRESS  $http_x_client_cert;   # replace with HAProxy's address as nginx sees it
       default          "";
   }
   ```

   `$realip_remote_addr` is the address the connection came from before `set_real_ip_from HAPROXY_ADDRESS; real_ip_header
   X-Forwarded-For;` replaced `$remote_addr`, so a browser that reaches nginx directly cannot name itself HAProxy. A certificate
   is about 1 to 3 KiB of base64; nginx's default header buffers (4 of 8 KiB) hold it.

   **The inheritance trap.** nginx inherits `proxy_set_header` from the `server` block into a `location` only when the
   location sets none of its own. A `location` that sets any (the sample's `Host`, say) inherits none, so a
   `proxy_set_header X-Client-Cert` at server level is silently not sent from it, and the person is never offered the
   certificate; the reverse, with the certificate header set only in a location, leaves the other locations without it and
   without the browser's own copy removed. Keep every `proxy_set_header` in one place: all in each proxying location (as in
   the sample), or all at server level with no location setting any.
4. In the portal's settings, `certificate_header` is the same name (lower case in the file), `trusted_proxies` is as before, and
   the certificate provider has `enrol = true` and `trust = "pinned"` (add `ca` only when the chain is forwarded). The portal's
   unit gets `StateDirectory={{ program }}-portal` and `StateDirectoryMode=0700`, since `ProtectSystem=strict` leaves nothing else
   writable, and the table lives there (`/var/lib/{{ program }}-portal`): the files hold who may sign in, and the portal warns at start
   about a `source` or `waiting` file a group or others can read. Build the plugin library from coqui-access and install it
   where `library` says, owned by root.
5. **The HAProxy to nginx hop** is where the header is believed, so it must be authenticated, not only encrypted: nginx on
   the HAProxy-facing server takes TLS 1.3 only (`ssl_protocols TLSv1.3;`) and requires HAProxy's own client certificate
   (`ssl_verify_client on; ssl_client_certificate HAPROXY-CLIENT-CA.pem;`), and HAProxy's backend line presents it and verifies
   nginx's (`server portal ADDRESS:PORT ssl crt HAPROXY-CLIENT.pem ca-file NGINX-CA.pem verify required sni str(PORTAL-NAME)
   ssl-min-ver TLSv1.3`). Without that, anything that can reach nginx's port from HAProxy's address, or become it, can send the
   header. Terminate the browser's side in HAProxy for the portal's name on a row of its own, with `ssl-min-ver TLSv1.3` there
   too, so a client that cannot do TLS 1.3 is not offered the certificate at all.

The portal believes the header only because it arrived on `socket`. Anything that can write to that socket (the proxy's group)
can sign in as anyone whose certificate is pinned, by sending the header itself.

**When nginx itself terminates the client certificate** (no HAProxy), it forwards the certificate as PEM, and the portal reads that
too, by what the value looks like, with no setting. Ask for the certificate, and forward the one escaped variable:

```nginx
server {
    listen 443 ssl;
    server_name {{ program }}.example;
    ssl_protocols TLSv1.3;
    ssl_certificate     PUBLIC.pem;
    ssl_certificate_key PUBLIC.key;

    # Ask for a certificate and do not judge it: the portal pins certificates itself. `optional` with `ssl_client_certificate`
    # (or `ssl_trusted_certificate`) would have nginx verify it against a CA instead, and refuse one that fails.
    ssl_verify_client optional_no_ca;

    location / {
        proxy_pass http://unix:/run/{{ program }}-portal/portal.sock;
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-Proto $scheme;
        proxy_set_header X-Forwarded-For $remote_addr;
        # Set from nginx's own variable, so a header the browser sent is replaced, and empty when it sent no certificate.
        proxy_set_header X-Client-Cert $ssl_client_escaped_cert;
    }
}
```

The portal accepts `$ssl_client_escaped_cert` (percent-encoded PEM; use this one), `$ssl_client_cert` (PEM whose continuation
lines nginx prefixes with a tab, deprecated by nginx, and not valid in a header, so one that arrives with its line breaks
folded to spaces is read too) and plain PEM, besides the base64 DER HAProxy sends. The limits are the same, measured on the
header as sent: one header, at most 16 KiB, at most eight certificates, and a value that does not decode is a refusal. A PEM is
read leaf first, in the order it is written; percent decoding leaves `+` as it is and refuses a `%` without two hex digits.

nginx forwards **only the leaf** (the chain a browser sent is not in any variable), so `trust = "ca"` cannot work behind it, since
it needs the intermediates: use `trust = "pinned"`, which needs the leaf alone, or have nginx verify the chain
(`ssl_verify_client optional;` with `ssl_client_certificate` or `ssl_trusted_certificate` naming the CA) and treat the pin as
the portal's own check. `optional_no_ca` also lets through a certificate nginx would have refused; the pin is the only check then.

The same caution holds as with HAProxy: the header is believed because of where it arrives. The portal's `socket` must be reachable
only by this nginx (`socket_group`), `trusted_proxies` must name it, and nginx must set the header itself in **every** `location`
that proxies to the portal (the inheritance trap above), or a browser's own `X-Client-Cert` reaches the portal on the one that
does not. A nginx that is not the browser's first hop must also drop the header from whoever is not the proxy before it, as the
`map` above does.

### Signing in by passkey

A passkey (WebAuthn) is a key pair the person's device holds for one site: the browser signs a challenge the portal made, the
device asks the person to unlock it (a fingerprint, a face, a PIN), and the portal checks the signature against the public key it
kept when the passkey was added. Nothing that signs in leaves the device, and a passkey made for this site answers no other, so a
look-alike page gets nothing to replay. `coqui_access_passkey` is the provider; it keeps the public keys and the challenges in
files, and the portal builds one instance of it for each thing it does (the challenge, the answer, the accounts and the
directory), which share nothing but those files, so it needs a `source` file:

```toml
authenticators = [
  { provider = "coqui_access_system" },
  { provider = "coqui_access_passkey", library = "/opt/{{ program }}/libcoqui_access_passkey_plugin.so",
    config = { rp_id = "{{ program }}.example", origins = ["https://{{ program }}.example"],
               source = { file = { path = "/var/lib/{{ program }}-portal/passkeys.toml", format = "toml" } } } },
]
```

- **The relying party is the portal's own host.** `rp_id` is the name the page is served at, never a parent domain: a passkey
  made for `{{ program }}.example` cannot be asked for by `www.example` or any sibling of it, and `example` would let every site under it
  ask for the same passkeys. `origins` is the one origin a browser signs in from (scheme, host and port). A browser offers
  WebAuthn only over HTTPS or on `http://localhost`, so the address the person types must be the name in `origins`: another
  name, such as the proxy's own address, signs no one in by passkey. For a development run on a loopback port,
  `allow_any_port = true` lets any port of `localhost` be the origin; the provider lists that among its non-default settings.
- **No name is typed.** The page's **Sign in with a passkey** asks the portal for a challenge with no account named and the
  browser offers the passkeys it holds for the site (a discoverable passkey: `resident_key` is `required` by default). There is
  no username-first form, because one would tell anyone which names hold passkeys. A passkey that follows a password in a chain
  (`["password", "passkey"]`) is asked for the account the password named, and only that account's passkeys are offered.
- **The device verifies the person.** `user_verification` is `required` by default, so a passkey alone is two factors: the device
  and the person's unlock. A device that does not verify the person is refused. Passkeys the platform syncs between devices are
  accepted unless the provider's `reject_synced` is set; the Passkeys page says which each one is.
- **A challenge is held for one browser and answered once.** `POST /portal/passkey` makes it and sets the cookie
  `__Host-canoa-passkey` (`HttpOnly`, `Secure`, `SameSite=Strict`, as long as the challenge lives, 300 seconds by default); the
  sign-in form posts `method=passkey` and the answer, which the portal checks only with the challenge that cookie names, taken
  as it is used. An answer with no cookie, another browser's cookie, a challenge made for another account or one already used
  is a failed try. The portal holds at most `max_passkey_ceremonies` (1024) challenges at once and the provider at most eight for
  one address (an IPv6 /64 counts as one), so a client that asks for many is answered `429` with `Retry-After`; a browser that
  asks again gives up the one it held. A challenge is asked only for a method the policy offers from where the browser is: from
  where it is not offered the answer is `403`, no challenge is made, and no provider is asked.
- **A failed try is counted like a wrong password**, by the address (the provider does not throttle), and the portal's usual
  limits, floor and `429` apply; a passkey names no account until it is right, so what is counted against an account's name is
  not touched by it. An account the passkey names but the system does not admit (`min_uid`, `groups`) is refused like any other.
- **A passkey is the account's by its user id and name.** Its account's record names its owner (`1000:alice`), so an account
  deleted and made again under the same name, or a user id given to another name, does not inherit the passkeys of the one
  before: they sign no one in, and the first passkey the new account adds replaces them. A passkey account that says nothing of
  whose it is signs no one in, and nobody adds a passkey to it: `{{ program }} portal passkeys remove NAME` takes it away.
- **Sessions end with the passkey.** A session a passkey opened records which one. Removing it, from the Passkeys page or with
  `{{ program }} portal passkeys remove`, ends the sessions it opened at their next use (a channel within a few seconds), and no other.

**Adding one** is on `/portal/passkeys`, which lists the account's passkeys (name, the day each was added and last used, whether
it syncs, whether it is disabled), names and removes them, and adds a new one. A passkey is a way in that works from anywhere
the policy accepts one, so adding one is held to **the strictest sign-in the policy accepts**: the policy is asked for the
purpose `enrol`, as for a one-time code, and the person shows again, on the page, what its rule asks for before the **Add a
passkey** button appears. A session opened by a cookie, by a password typed inside the network, or by anything else the `enrol`
rule does not name adds nothing; with no `enrol` rule nobody can add a passkey and the page says so. The steps shown are kept
in a pending state bound to that session for `enrol_seconds` and are used up by one registration. Naming and removing a passkey
need only the session: a stolen cookie can take a way in out, and never put one in.

The first passkey has no passkey to show, so it is added after the other things the `enrol` rule names, a certificate or a
password with a one-time code, say. An `enrol` rule that allows a password alone lets anyone who knows the password, from where
the rule allows, add a passkey that then signs in from wherever a passkey is accepted: write the rule to ask as much as the way in
you want to protect, and drop a step of it for the first passkey only for as long as that takes.

`{{ program }} portal --config FILE passkeys ...`, run as the portal's account, is the administrator's way, and there is no way to add
one from the command line, since a passkey is made by the person's device:

```sh
{{ program }} portal --config /etc/{{ program }}/{{ config_file }} passkeys list                  # one JSON line per passkey: user, id, label, added, last_used, synced, disabled; never a key
{{ program }} portal --config /etc/{{ program }}/{{ config_file }} passkeys remove alice ID       # one passkey of alice
{{ program }} portal --config /etc/{{ program }}/{{ config_file }} passkeys remove alice          # every passkey of alice, or the record kept under alice that cannot be read
```

Enrolled certificates have the same pair, run as the portal's account:

```sh
{{ program }} portal --config /etc/{{ program }}/{{ config_file }} certificates list                # one JSON line per record: user, disabled, unreadable, unowned; never a fingerprint
{{ program }} portal --config /etc/{{ program }}/{{ config_file }} certificates remove alice       # the record kept under alice, disabled or unreadable as it may be
```

**Whose a record is.** Each record the portal writes for a code, a passkey or a certificate names its owner, the account's user
id and name (`1000:alice`), and the portal compares that owner with the account at every sign-in and on every page; a record of
another owner, or of none, opens nothing. The providers that keep owners (`coqui_access_totp`, `coqui_access_passkey`,
`coqui_access_mtls`) are given `owned_only = true` unless the entry's `config` says otherwise, so a record of none is refused by
the provider too. **At its first start after an upgrade**, before it answers anybody, the portal writes the owner onto each record
made before: a code from its key (`1000:alice`), a passkey account or a certificate from its name and the `uid:<id>` group the
portal wrote on it then, never from whoever holds the name now. A record with no such group (a certificate pinned by hand, say)
says nothing of whose it is: it stays as it was, signs no one in, and the log names it with the command that removes it
(`certificates remove NAME`, `passkeys remove NAME`, `factor reset --id KEY`); the listings mark it `unowned`. **Remove each such
record**, and the person enrols again. When a provider's table cannot be reached at the start, the portal starts all the same and
tries again at the next sign-in through that provider, at most once a minute; until then that provider's older records sign no
one in.

**A record that cannot be read.** A provider whose table reads record by record (a database, or records sealed under a key) can
hold a record it cannot read, for one whose key is no longer given. The portal never takes such a record for none: whoever it is
kept for is asked for that code or passkey and refused (`503`), no code or passkey is set up and no certificate enrolled or
removed in its place, and the log names the record at each try. At its start the portal writes each such record to the log with
the command that takes it away (`factor reset --id KEY`, `passkeys remove NAME`, `certificates remove NAME`); the listings mark
it `unreadable`. Giving the key back makes it readable again.

The command refuses to run as an account that does not own the provider's files (`source`, `pending`, `ceremonies`, and their
locks) and the folder they are in. The files hold public keys and challenges, nothing that signs in, but they say who can; keep
them where only the portal's account can read them, as the state directory does. Every passkey added or removed on the page is
logged at `warn` with the account, the credential's id and the browser's address, never an answer.

### Which ways in a connection may use

`sign_in_policy` decides which of the ways in above a connection may use, and whether the steps a sign-in has passed are enough.
It is a coqui-access
[sign-in policy](https://github.com/Boriken-Dev/coqui-access/blob/main/docs/sign-in.md): `provider` defaults to the rules
provider `coqui_signin_rules`, which is built in, and any other comes from a `library` as an authenticator does. A password
only from inside a network and a certificate from anywhere:

```toml
[[sign_in_policy.config.rule]]
networks = ["10.0.0.0/8"]
allow = [["password"], ["certificate"]]

[[sign_in_policy.config.rule]]
allow = [["certificate"]]
```

A passkey wherever a certificate is accepted, and a passkey added only after a certificate, a passkey or a password with a
one-time code is shown again (`purposes` names what a rule is for: without it a rule is for signing in and for using a session):

```toml
[[sign_in_policy.config.rule]]
purposes = ["enrol"]
allow = [["certificate"], ["passkey"], ["password", "totp"]]

[[sign_in_policy.config.rule]]
networks = ["10.0.0.0/8"]
allow = [["password"], ["certificate"], ["passkey"]]

[[sign_in_policy.config.rule]]
allow = [["certificate"], ["passkey"], ["password", "totp"]]
```

The rules are tried in order; the first whose conditions hold decides. An address outside 10.0.0.0/8, an IPv6 address and an
address the portal could not determine all fall to the second rule, so put the strictest last. Each `allow` is a list of
chains; a chain is a set of methods that must all succeed for one account. With no `sign_in_policy`, each way in the portal has
is enough alone, from anywhere.

- **The app offers only what is allowed.** `GET /portal/methods` lists the methods the policy allows for
  that connection, in the policy's order, and nothing else.
- **A refused method is refused first.** A sign-in by a method the policy does not offer from where the browser is gets `403`
  before the throttle counts it and before any provider is asked: a password from outside 10.0.0.0/8 never reaches PAM or a
  directory, and counts against no address and no account. The log line names the method, the address and the rule, never a
  name that was typed.
- **A valid credential is decided again.** Once a provider accepts it, the policy is asked once more with the account it named
  (its user id, name and groups) and the step passed. If that is enough, the session opens and records the steps; if it is not
  (a chain that needs more, or a rule for that account that does not allow the method), the answer, the count and the delay
  are those of a wrong password, so nothing tells the two apart. So is a policy that cannot decide at that point: it answers
  as a refusal and the log says why. A password retyped at `/portal/certificate` is a password
  sent: the policy decides whether this connection may send one before anything is asked.
- **A session is decided again when it is used.** `/{{ config_file }}`, `/portal/pair`, each new channel, `/portal/session` and
  `/portal/certificate` decide with the steps the session was opened with, the account's groups now and the address the
  browser is at now. When the directory cannot say which groups the account is in, that request answers `503` and the
  session stands. A session that is no longer enough ends (`401`; the app goes
  back to the sign-in page): a password session carried out of 10.0.0.0/8 ends at its next use, and a laptop that moves from
  the office to elsewhere signs in again with its certificate. A certificate session stands wherever it is.
- **The address** is the one the proxy reports: on `socket`, `client_address_header` read from the right, the first hop that is
  not in `trusted_proxies` (an address, `10.0.0.1`, or a network, `10.0.0.0/24`); on `listen`, the connection's own peer. With nginx in front, either of these sets it (the first is the
  portal's default):

  ```nginx
  proxy_set_header X-Forwarded-For $remote_addr;
  proxy_set_header X-Real-IP $remote_addr;      # with client_address_header = "x-real-ip"
  ```

  A port after an address (`203.0.113.5:443`, `[2001:db8::1]:443`) is dropped. When the header is missing, every hop in it is in
  `trusted_proxies`, or the first hop that is not is no address (text, an empty item), the address is **unknown**; what stands
  left of that hop is the browser's own text and is never read. An unknown address matches no
  network, and the policy is told so, never a placeholder. Addresses are compared as the address they are
  (`::ffff:10.0.0.1` is `10.0.0.1`). **List every proxy in front of the portal in `trusted_proxies`.** With HAProxy in front of
  nginx, nginx puts the address it was connected from in the header, and that is HAProxy's own, inside your network, whenever
  HAProxy did not add the browser's: unless HAProxy is listed, the portal takes it for the browser and every browser reads as
  inside. Listed, a hop that carries no browser address reads as unknown, which is outside.
- **A policy that cannot decide offers nothing.** The page, `/portal/methods` and the sign-in answer `503` and the log says
  why; the portal never falls back to allowing.
- **A chain of more than one method** (`["password", "totp"]`) is asked for step by step; see "A second step" below.
- **Providers are told apart by their id.** The policy names a provider by the id its `authenticators` entry has, so two
  entries with the same id cannot be told apart: the first is asked, and naming the id never reaches the second.
- The log says which policy is in force when the portal starts: `sign-in policy: 2 rules`, the provider's id, or `none: every
  method from anywhere`.

### The way in the app shows

The app shows the ways in as tabs, one form at a time, in the order the policy gave the methods for that connection and purpose
(sign-in, or the again of setting a code or a passkey up), and the first is the one shown: put the way you want people to use first
in `allow`. On a narrow screen, or for more than four ways in, the app shows a list in place of the tabs. The portal's own pages
(the one-time code, passkeys and certificate pages, which a signed-in person opens) draw the same chooser with links to
`?method=ID` (`password`, `certificate`, `passkey`, `totp`, `recovery_code`) and a script that shows a list and the arrow keys;
only the passkey form needs the script.

### A second step

A chain of more than one method makes a sign-in take more than one step. The one-time code (`totp`) and the recovery code
(`recovery_code`) are the methods that follow another: they are checked for the account an earlier step named, so the policy
never offers them first.

```toml
authenticators = [
  { provider = "coqui_access_system" },
  { provider = "coqui_access_totp", library = "/opt/{{ program }}/libcoqui_access_totp_plugin.so",
    config = { source = { file = { path = "/var/lib/{{ program }}-portal/totp.toml", format = "toml" } }, issuer = "{{ name }}" } },
]

# From inside the network only, a person who has no code yet may set one up while signing in, with their password. Nothing else
# lets a sign-in do that: a rule for `enrol` does not (see "Setting a code up").
[[sign_in_policy.config.rule]]
purposes = ["enrol_first"]
networks = ["10.0.0.0/8"]
allow = [["password"]]

# Setting a code up again, signed in, needs the password typed again.
[[sign_in_policy.config.rule]]
purposes = ["enrol"]
allow = [["password"]]

# Outside the network a code follows the password; inside it the password is enough.

[[sign_in_policy.config.rule]]
networks = ["10.0.0.0/8"]
allow = [["password"]]

[[sign_in_policy.config.rule]]
allow = [["password", "totp"], ["password", "recovery_code"]]
```

The one-time code provider needs a `source` file: the portal asks it to check codes and to set them up, and the file is what
the two share. It is the factor itself, a readable secret for each account, so keep it where only the portal's account can read
it (the unit's `StateDirectory={{ program }}-portal`, mode `0700`). Install the library like any other, owned by root.

- **A pending sign-in.** When the steps passed are not enough and the policy offers more, the portal keeps what has passed in
  memory and gives the browser the cookie `__Host-canoa-pending` (`HttpOnly`, `Secure`, `SameSite=Strict`) naming it. The page
  then asks for the next step: the app shows a code field, a **Recovery code** tab where the policy offers one, a line
  saying the browser must present its certificate where that is the step, and **Start over** (`POST /portal/login` with
  `method=cancel`). `GET /portal/methods` with the cookie answers `{"step": "next", "methods": [...]}`. When a sign-in by password
  carries a certificate on the proxy's socket and the next step may be a certificate, that is tried in the same request.
  The portal keeps pending sign-ins in memory, through coqui-access's flow, so its restarting ends every one of them.
- **It ends.** After `pending_seconds` (default 300, counted in whole seconds) or `max_pending_tries` tries (default 5), right or
  wrong, the sign-in ends and the page starts over; the try that comes after the last is not checked. A try the throttle refuses
  (`429`) uses none of the sign-in's tries.
- **A step names the same account.** A code is presented for the account the first step named, and nothing the browser sends
  names another. A password or certificate that names a different account fails and counts.
- **Guessing a code is bounded four ways.** Each try is counted like a wrong password for the address and the account, which
  stops it at `max_failures_per_pair`; each also counts for the account, from any address, and after
  `max_factor_failures_per_person` failures (default 5) in `failure_window_seconds`, or `max_factor_failures_per_day`
  (default 20) in `factor_day_seconds` (a day), further tries for that account are refused without asking the provider,
  whichever address they come from and however often the person starts over; and the provider delays an account itself after
  wrong codes in a row. **Keep the provider's own lockout on** (`lockout_after`, 5 by default): it is the one count that also
  holds if the portal's memory is lost by a restart, and `lockout_after = 0` leaves a restart giving a guesser a fresh count. A
  refused try is a failed one for its address, and the portal logs the first of them at `warn`, saying which limit and from
  where, never a name: it is what someone guessing at an account looks like. The cost is that someone who knows the password
  can keep the code step shut for that person while they keep failing; the window's failures leave it as time passes, so it is
  not for good, but the day's cap holds a day. **Changing the account's password is the remedy for a lock-out**: whoever was
  guessing needed the old one, and the person's counts, which the portal keeps in memory, do not change with it. An
  administrator clears them with `{{ program }} portal --config FILE factor unlock NAME`: the provider notes the time in its own table (an account with no code has nothing to clear), a
  running portal clears the account's counts at its next try for it (no restart, and once for each unlock), and the provider's
  own delay of the account ends with it. Restarting the portal clears every count. The first refusal in a window is logged at
  `warn`, naming the account, the address and which limit, and the ones after it at `info`. Every failed step is answered no sooner than `failure_floor` after the request began.
- **A session does not outlive its code.** A session opened with a code or a recovery code remembers which code it was, and is
  looked at again at each use and, for a channel left open, every few seconds: it ends when the account has no code, when an
  administrator disabled or reset it, and when the code is another one than the session was made with (one set up again). The
  record of when a code was made is in whole seconds, so a code replaced within the second of the one before is not told apart.
- **A code is the account's, by name and user id.** A code is kept under both (`1000:alice`), so a user id made again for
  another account does not find the code of the one before, and a recovery code of one is no recovery code of the other. An
  account that has no code but whose user id has a code or a reset mark under **another name** (it was renamed, or another was
  made in its place) counts as reset: it is not open to setting a first code up for itself, and an administrator's `enrol`
  lifts that. A code table that cannot be read is neither "has" nor "has not": a request answers `503` and a session or channel
  stays until it can be.

#### Setting a code up

`GET /portal/factor` says whether the account has a code. The policy decides who may set one up, and **with no rule for it only
an administrator does**. Two purposes, because they are not the same trust:

- A signed-in person is asked as `enrol`: the policy says which factors they must show again (the password typed again, say);
  they do, as at sign-in and through the same counts, and only then is a code set up. The cookie of a session alone sets
  nothing up.
- A sign-in that has passed its first step and is asked for a code the account does not have is asked as `enrol_first`, and
  **only a rule that names `enrol_first` lets it**; a rule for `enrol` does not. There is no session yet, so whoever holds the
  steps passed (a stolen password, say) is who would set the code up, and the person it belongs to is shut out. Write that
  rule for the networks and factors you trust with it, as the example above does, or leave it out and have an administrator
  set codes up. An account that has a code is never offered this: its password alone cannot replace the code. A first setup
  during a sign-in is logged at `warn`, with the address.
- The page shows the `otpauth://` link as text and as a QR code (drawn by the portal as an inline image, with no script), the
  recovery codes once, and a field for the first code from the app. Nothing is a factor until that code confirms it, and it is
  spent. In a sign-in, the confirming code is also the step the sign-in was waiting for. Starting again replaces the setup
  waiting; the code in use keeps working until a new one is confirmed.
- A person who already has a code replaces it only after showing it: the `enrol` rule must ask for `totp` (or `recovery_code`) among its
  factors, and the person shows one. A rule that asks for a password alone leaves no way to replace a code from the page; an
  administrator `reset`s the account and sets the next one up.
- Whoever holds the first factor can set up a code for an account that has none, where an `enrol_first` rule allows it. That is
  what such a rule says.
- **The desktop app opens this page in the system's browser, which holds none of the app's cookies.** The app posts `/portal/handoff`
  with its pending sign-in's cookie and opens the `Portal-Handoff` address, `GET /portal/factor?handoff=STRING`. The string is
  good once, for sixty seconds, and only for a sign-in that is pending; the portal answers it with `303 /portal/factor` and a pending
  cookie of its own for that browser, a copy of the same steps, so setting the code up there is what the page already says, and
  the app's own sign-in goes on beside it. A used, old or unknown string is `303 /portal/login` and sets nothing.

`{{ program }} portal --config FILE factor ...`, run as the portal's account, is the administrator's way:

```sh
{{ program }} portal --config /etc/{{ program }}/{{ config_file }} factor list                    # one JSON line per account: id, user, enrolled, disabled, waiting, reset, unreadable, unowned
{{ program }} portal --config /etc/{{ program }}/{{ config_file }} factor enrol alice              # prints the link and the recovery codes, once; refused for an account that has a code: reset it first
{{ program }} portal --config /etc/{{ program }}/{{ config_file }} factor enrol alice --code 123456  # the first code from the app confirms it
{{ program }} portal --config /etc/{{ program }}/{{ config_file }} factor reset alice              # removes the code, its recovery codes and any setup waiting
{{ program }} portal --config /etc/{{ program }}/{{ config_file }} factor reset --id 1000:alice    # the same by the id `list` shows, for an account that is gone
{{ program }} portal --config /etc/{{ program }}/{{ config_file }} factor unlock alice             # clears the account's failure counts, after its password was changed
```

After `reset`, the sessions that used the code end at their next use (a channel within a few seconds), and the account is
**marked**: it sets no code up for itself, whatever rule there is, until an administrator sets one up with `enrol` and
`--code`. Reset is for a code that was lost or may be someone else's, which usually means the password was too: **change the
account's password as well**, or the one who held both is back in with the password alone. The link and the codes `enrol`
prints are the factor: treat that output as a secret. No log line, error message or page other than that answer holds a link, a
code or a recovery code.

The provider takes the code away and keeps the mark in one write under its table's lock, so a reset that is interrupted leaves the
account with its code and no mark, and one that is not leaves the mark and no code. An account the provider holds no code for
(one whose setup was never confirmed) is not marked. The command refuses to run as an account that does not own the one-time code provider's files (`source`, `pending`, `waiting`, and their locks) and the folders they are in: it would make files the portal's account cannot read, and every code step would answer `503`. Files of other providers, a password table under a folder root owns, say, are not its concern. The provider is the one whose authenticator takes one-time codes. Run it as the portal's account, for instance
`sudo -u {{ program }}`.

## The person's host: `{{ program }} serve --portal`

```sh
{{ program }} serve --portal /run/{{ program }}/NAME --portal-user {{ program }} --portal-group {{ program }}-users --supervised
```

Every entry and the control channel listen on a Unix socket in the directory (`entries/ENTRY.sock`, `control.sock`), whatever
{{ config_file }} says of an address, and the web app is not served from it. `link.sock` is a link of the same kind as the one a paired
key's is, without a proof: only the portal's user is let in, and the system's word for who runs the connecting process is
checked before a byte is read. The portal opens one stream of it for each request of the introduction and gets one answer, both
typed values: the host's id, method and entries (`index`), accepting a key that connected and is waiting, as `{{ program }} accept`
does (`accept`), removing one (`revoke`), and what the host is doing (`activity`: whether it is busy, how long nothing has held it
and what holds it). A host is busy while any of
these holds it: a prompt turn (`turn`, with the entry's name), a terminal's shell, a program it started that has not ended
(`program`), a session that outlives its connection or a task another agent was handed (`session`), a call of a service
(`service`), a channel open on it (`connection`) and the person's keep-awake setting (`awake`). `idle_ms` is how long nothing
has held it; it counts from the host's last request from the portal other than `activity`, so a host the portal has just
started is not idle. No reason carries a prompt, a path or an output.

With `--portal-idle SECONDS` the host ends itself, with status 0, once it has been idle that long; a unit with
`Restart=on-failure` leaves it stopped. The portal's own `idle_seconds` is the other half: it stops a host with no channel
open only when the host says it has been idle for that long too, or cannot say.

The host **refuses to run**, whatever the portal asked for, as root, in the system and dynamic-user ranges (61184 to 65535,
`nobody` included; the ids a directory gives people are larger or smaller), as a user id below `--portal-min-uid` (default
1000), as an account in none of the `--portal-group` groups (at least one must be named, and the unit fixes them; a group is matched by its numeric id, so a name with a space holds), as an
account whose name (`USER`, which systemd sets for `User=`) is not the last part of the directory, or with a directory its
account does not own. This is the check that decides: the portal, the helper and the polkit rule are only earlier ones. The unit
below makes those agree; a portal asked to start a host for another name would otherwise run it as that account.

To admit every account the other rules let through without keeping a group of them, put `--portal-admit any` in the unit in
place of `--portal-group`. It asks for no group and keeps every refusal above (root, the system ranges, `--portal-min-uid`, the
name and the directory); `--portal-admit groups` is the default, and any other value ends the start with status 2 naming it.
The portal's own `groups` and the helper's `ALLOWED_GROUPS` are separate settings and are not changed by it.

The sockets' mode lets any local user connect. What keeps another account out is the host: it asks the system whose process is
at the other end of each connection and closes any that is not `--portal-user`, before reading a byte. The portal does the same
in the other direction: it dials a person's socket for that person's user id and turns away a socket whose maker is anyone
else, so a link in the person's own folder to another person's socket leads nowhere. Whoever reaches the control socket has signed in
as that person, so each key it introduces holds every page grant on the control channel (see [the host](host.md)) without being
named in {{ config_file }}: the limit is the portal's sign-in, not the key. A key the portal introduces after the person's sign-in is
also marked as that person's own device, on that person's host only, so the page is served as the app is, including the methods only
the person may call; removing the key removes the mark, and a key that reached another person's host through that person's sign-in is
marked there and nowhere else. A host started before the portal marked keys marks the keys it already accepts when it starts.

## Setting it up

The portal's settings are the `[portal]` table of the system's {{ config_file }} (`/etc/{{ program }}/{{ config_file }}` on Linux,
or the files `--config` names, the last highest); every key is optional, and every key of this guide is a key of that table. A
`[portal]` in the account's own {{ config_file }} is ignored with a word on standard error: a person must not set what the
portal enforces. The same file is read by every user's host, so it is readable by all of them: a provider's `config` names the
environment variable that holds a secret (`bind_password_env`) and never the secret, and the portal refuses a `config` that holds
one as text. `{{ program }} portal config get [KEY]`, `set KEY VALUE` (checked against the whole table first) and `unset KEY`
read and change the table, as an account that may write the file; Settings, Advanced, Portal shows it and does not write it.
When `systemctl` of `[portal.instances.settings]` is the root helper `canoa-instance`, `min_uid` and `groups` must say what its `MIN_UID` and `ALLOWED_GROUPS` say,
and the portal does not start when they differ.

```toml
socket = "/run/{{ program }}-portal/portal.sock"   # what the proxy reaches the portal at
socket_group = "{{ program }}-proxy"                # the group that may connect to it: the proxy's user and this account only
site = "/opt/{{ program }}/site"               # the web app's build (flutter build web --csp --no-web-resources-cdn)
# database = "/var/lib/{{ program }}-portal/portal.sqlite3"   # where signed-in browsers are kept, see "Its database"
# brand = "/etc/{{ program }}/brand.json"      # the name and mark of the portal's pages, see "The portal's pages carry a brand"; the build's own when unset
# base_path = "/"                      # the path the proxy serves the portal under, such as "/{{ program }}/", see "Under a path prefix"
# adjust_contrast = true               # move the pages' accent and notice text until each holds a contrast of 4.5; false uses the default look's colours as given
pam_service = "{{ program }}"                 # its file needs `auth` and `account` lines, see "The PAM service"
# account_check = "pam"                # ask PAM at each lookup whether the account may sign in; "off" asks nothing
min_uid = 1000                         # the lowest user id that may sign in; root never may
groups = ["{{ program }}-users"]               # the groups an account must be in: name them
hosts = ["{{ program }}.example"]              # Host names a request may carry, besides localhost and addresses
authenticators = [{ provider = "coqui_access_system" }]   # see "Signing in"
certificate_header = "x-client-cert"   # where the proxy puts the browser's certificate (base64 DER, or PEM, plain or percent-encoded)
enrol_seconds = 600                    # how long after a password sign-in a certificate may be pinned, and after showing the enrol factors a code set up
trusted_proxies = []                   # proxies of ours, addresses or networks ("10.0.0.0/24"), that may appear in X-Forwarded-For after the browser's address
client_address_header = "x-forwarded-for"   # or the header your proxy puts the browser's address in
# sign_in_policy: which ways in a connection may use, from where; a table, see "Which ways in a connection may use"
session_seconds = 28800
max_sessions_per_user = 8
idle_seconds = 1800
max_hosts = 64
max_message_bytes = 4194304
ping_seconds = 20                      # a ping on each relayed channel this often (0: none); two unanswered close it
# office = false                       # serve the Office add-in under /office/ and let a sign-in end in the Office dialog, see "The Office add-in"
# office_frames = ["https://*.officeapps.live.com"]   # with office: origins besides the built-in ones that may frame the add-in's pages
# office_handoff_seconds = 60          # with office: how long a sign-in that ended in the dialog waits for the task pane to claim it
max_failures_per_pair = 3
max_failures_per_address = 10
slow_after_user_failures = 4
slow_seconds = 2
failure_window_seconds = 900
failure_floor_seconds = 2
pending_seconds = 300                  # how long a sign-in that passed a step waits for the next
max_pending_tries = 5                  # tries it allows at the next steps
max_factor_failures_per_person = 5     # failed second-step tries for one account, from anywhere, in the window
max_factor_failures_per_day = 20       # and in factor_day_seconds
factor_day_seconds = 86400
max_passkey_ceremonies = 1024          # passkey challenges waiting for their answers at once, from every browser

# The two tables below are `[portal.instances]` and `[portal.instances.settings]` in the file.
[instances]                            # what starts and stops each person's host, see "The instance controller"
controller = "system"                  # the provider's id: `system`, `docker` (Docker and Podman) and `kubernetes` are built in; any other names the `library` that provides it
# library = "/usr/lib/{{ program }}/other_controller.so"   # owned by root and written by no one else, as an authenticator's is
# The keys below matter to a controller that runs hosts in containers; the system controller reads none of them.
# map = "required"                     # `required`, `when_possible` or `never`: whether each person is given ids of their own outside
# rights = "root-alias"                # `root-alias` (their name on user id 0, no sudo) or `sudo` (user 1000 with sudo and no password)
# storage = "persistent"               # `persistent` or `instance` (lost with the instance), and storage_bytes for its size
# cpu_millis = 2000                    # limits of one instance, with memory_bytes = 2147483648 and pids = 512

[instances.identity]                   # who a person is to a container controller, and the ids outside that are theirs
# source = "sign-in"                   # `sign-in`: the key is the id the sign-in gave (uid:N); `generated`: the name (name:NAME)
# outer_base = 2200000000              # the first id outside the portal gives, then map_size = 65536 for each person,
# people = 10000                       # for at most this many; outer_base + people * map_size stays below 4294967295

[instances.settings]                   # the provider's own keys; the system controller's are these
socket_dir = "/run/{{ program }}"             # where each person's host keeps its sockets, DIR/NAME
unit = "{{ program }}@{user}.service"         # the person's unit, {user} standing for the account
# systemctl = "systemctl"              # what starts and stops it; with the helper below, its path
# elevate = []                         # a command put before it, such as ["sudo", "-n"], for a machine with no polkit rule
# timeout_seconds = 60                 # how long a call to it may take
```

### Its database

The portal keeps the sessions of signed-in browsers in one SQLite file of its own, `database` (default
`/var/lib/{{ program }}-portal/portal.sqlite3`, in the unit's `StateDirectory={{ program }}-portal`), so that a restart signs nobody
out. It holds the digest of each token a browser carries and what each session was signed in with, never a token that opens one.
The portal makes the file readable and writable by its own account alone (mode `0600`, narrowed at each start) and refuses a link
or a folder in its place. A file that cannot be opened stops the portal at its start with a sentence that names it; one that cannot
be read or written later answers `503` and signs nobody in or out until it can. Do not point it at a person's host's
`sessions.sqlite3` or `history.sqlite3`. Waiting sign-ins and the Office dialog's hand-offs are not in it: they live in memory and a
restart starts them over.

The people a container controller gives slots to (`{{ program }} portal people`, above) are in the same file, in two tables. A portal of
an earlier version kept them in a file of JSON lines, `people.jsonl` (the `[portal.instances.identity] ledger` setting, by default in
the same folder, `/var/lib/{{ program }}-portal/people.jsonl`). **Updating a portal that has instances running** takes one step more,
once, because a database with no people would give each person a new slot, and so a new person's storage and ids:

1. Stop the portal. Take the `ledger` line out of `[portal.instances.identity]` of its {{ config_file }} (the key is gone, and a
   {{ config_file }} that still names it stops the portal at its start); `database` is where the people are now.
2. Install the new version. Do not start the portal yet.
3. As the portal's account, import the old file: `{{ program }} portal people import /var/lib/{{ program }}-portal/people.jsonl`
   (the path your `ledger` named). It reads the file whole and writes every person, with their slot, in one write, and a counter at
   least one past the highest slot and the file's own `next`, so no slot is given twice. It prints how many people it imported.
4. Check them with `{{ program }} portal people list`, then start the portal.

The import changes nothing, and says why, when the file cannot be read (the message names the line), names a key or a slot twice, or
the database already holds people: it is made once, into an empty table. The file is read by this command and by nothing else, and
it is not deleted; keep it until the list is as you expect, then remove it. A portal started on an empty database while its
controller lists instances **refuses to start** and names `{{ program }} portal people import`: those instances belong to people it
would not remember. A portal that never had instances (a new one) starts as it did.

### The instance controller

The portal does not start a host itself: it asks the provider `[portal.instances] controller` names, of the `instance_controller` kind,
to start, stop and describe the instance of one person, and is told where to reach it. `system` is built in and does what the
portal always did (the template unit, as that account, with the sockets in `socket_dir/NAME`); another is a library an
extension or an administrator provides, loaded under the rules of an authenticator's library. `unit`, `systemctl` and
`elevate` are the system controller's settings and are written under `[portal.instances.settings]`. `{{ program }} portal instances list`
prints each instance with what its host says it is doing, and `{{ program }} portal instances stop NAME` ends one, busy or not.

The same is in the app, in Settings under Advanced, on the Portal page: each person's instance with its state, what holds it and
its storage; Stop, and Remove, which ends the instance and deletes the person's storage after asking; and the settings that name the
controller, drawn from the form the controller describes. The page is the administrator's: it is there on the host that reads the
portal's own {{ config_file }}, for the application running on it or a key that host's `[host.control]` gives the grant `portal`, and never
for a person the portal serves, whose host answers none of it. A change is written to the system's {{ config_file }}, as
`{{ program }} portal config set` writes it, after the portal has been asked whether it would take the whole table; the running
portal reads its settings when it starts, so it takes the change at its next start.

A controller that runs each host in a container has no account of the person's to name them by, so the portal keeps its people in
its own database (`database`, below): the first time a person is started they are given the next slot of a counter, and
the slot names their instance and storage and is the slice of ids outside that the controller maps their root to
(`outer_base + slot * map_size`). A slot is never given twice, not even after `{{ program }} portal people release KEY`, so no one
inherits another's files. A person is known by the id the sign-in gave them (`uid:N`), or by their name (`source = "generated"`); a
second name for one id is refused, and a name that comes back under another id is a new person. The people are two tables of that
database, written only by the portal and by `{{ program }} portal people`, in one write each, so portals and the command agree;
a database that cannot be read stops the portal at start and is never begun again from nothing. `portal people list` shows them, and
`portal people check` prints the accounts and sub-id ranges of the machine that lie inside the range, which the portal also logs when
it starts. The commands are run as the portal's account (status 2 when the database belongs to another). The system controller, which
runs a person as their own account, keeps no people.

`docker` runs each host in a container of a Docker or Podman engine, reached over the engine's own HTTP API (the engine's Unix
socket, a Windows named pipe, or an address) and never its command line. Its settings, under `[portal.instances.settings]`:
`image` (required; a digest is what a portal should name), `pull` (`never`, `missing` or `always`; default `missing`), `socket` or
`address` (`unix:///path`, `npipe:////./pipe/NAME`, `tcp://HOST:PORT`, `https://HOST:PORT`; the engine's own local address when
neither is given), `engine` (`docker` or `podman`; the engine says which it is when this is left out), `network` (the network the
portal and the instances share, each instance reached by its name on it; empty publishes the host's port on `127.0.0.1` only),
`parent` (a cgroup the instances sit under), `runtime`, `labels` (`KEY=VALUE`), `portal_id` (what marks this portal's
containers and volumes; two portals on one engine never touch each other's), `link_port` (default 7870), `instance_memory`
(an instance store in a tmpfs), `timeout_seconds` and `pull_timeout_seconds`. Everything a person has is in the engine, found by
name and label, so a portal that starts again loses nothing: the container `canoa-p<slot>` and, with persistent storage, the volume
`canoa-home-<slot>`. A container is made again at each start, so an image or setting change applies at the next one, and the
host's own exit when it has been idle leaves the volume. An engine that cannot keep a person's root from being the machine's is
refused before anything is made: Podman maps each person's root to the person's own range of ids; Docker has one map for its
whole daemon (`userns-remap`, or its rootless mode), which every person then shares. For an `https` address, `ca_file` names the
file whose certificates are the engine's only trust (the system's when it is left out), and `cert_file` (with `key_file` when the key
is in another file) the client certificate it asks for.

`kubernetes` runs each host in a pod of a cluster, through the cluster's HTTPS API and never `kubectl`. The cluster is named by
`kubeconfig` (an absolute path; `context` for one other than its current), or by `api` with `ca_file` and a token in the variable
`token_env` or the file `token_file` (read again for every request, so a rotated token works), or, when neither is set, it is the
cluster the portal itself runs in: its service account's certificate authority and token. A token is never a setting, and is sent only
over TLS or to this computer. A kubeconfig whose login runs a program (`exec`), or that skips verification, is refused. The rest:
`image` (required), `pull` (`never`, `missing` or `always`, as the kubelet's `Never`, `IfNotPresent` and `Always`), `namespace` (default
`canoa-people`), `pull_secret`, `storage_class`, `runtime_class`, `node_selector` and `tolerations`, `labels`, `portal_id` (lower-case
letters, digits and `-`), `link_port`, `instance_memory` (an instance store in memory), `timeout_seconds` and `start_seconds` (how long
a pod may take to run its host, default 180). Each person has a bare pod `canoa-p<slot>`, a secret `canoa-link-<slot>` that holds the
link's key (mounted as a file the host reads, and in no environment variable, argument or label) and, with persistent storage, a
claim `canoa-home-<slot>`; all are found again by label, so a portal that starts again loses nothing. The pod runs with
`hostUsers: false`, so the kubelet maps the person's root to an id of its own outside (a cluster that does not keep the field is
refused and the pod removed, since root inside would be the node's root), a read-only root, no capabilities, no service account
token and the limits the portal gives. It needs Kubernetes 1.30 or later, nodes with a user-namespace-capable runtime (containerd 2.0
or CRI-O 1.25, `runc` 1.2 or `crun` 1.9) and a `kubelet` entry in `/etc/subuid` and `/etc/subgid`. The portal's own account in the
namespace needs a `Role` that lets it get, list, create and delete pods and claims, and get, create and delete secrets, and nothing
else (no `pods/exec`, no list of secrets). The host's own exit when it has been idle leaves the claim; `stop` removes the pod and
the secret, `remove_storage` the claim.

A controller that reaches the host over the network does not use its sockets as a user. The host runs with `serve --portal-namespace
--portal-link tcp:7870`: it accepts user id 0 because the container's user namespace maps it to an id that is not root outside (and
applies the lowest id and the system ranges to that id), and it listens on one TCP port. The portal makes a key for each start,
the controller puts it where the host reads it (`--portal-link-key`, by default `/run/{{ program }}/link.key`), and each end
makes a key pair from it, one for the host and one for the portal, and admits only the other's. The link is the same sealed,
multiplexed link a paired key's is: the portal can tell it reached the host it started and not another process at that address
(a host that holds another key shows another identity, and the portal refuses it), and the host serves nothing to a caller whose
identity is not the one the key makes. The proof has five seconds in all, however slowly a caller sends, and each address may be
proving at most eight connections at once. A connection that fails the proof is shut down at once and holds its place until it
is gone, whatever its caller goes on sending, and until it has proved itself a caller may send only messages the size of a
proof's. What follows the proof is sealed under keys made fresh for each connection, so a machine
on the network between the portal and the container can neither read nor change what the two say to each other, and a key
that leaks later opens nothing that was said before. The portal may open the introduction (which the host answers itself), the control channel and one
entry, and nothing else the link could carry. `{{ program }} container-entry` is what a container runs first: it makes the
person's `passwd` and `group` (and `sudoers` with `rights = "sudo"`) from `CANOA_USER` and `CANOA_RIGHTS`, makes the folder of the
sockets and runs `serve` as them.

`listen = "127.0.0.1:7890"` opens a loopback TCP address as well, for development: any local user can connect to it, or bind
it first while the portal is down, so what a client says there about the browser's address is never believed and passwords
must not cross it. Behind a proxy, use `socket` alone. The browser's address is believed only on `socket`.

**Start and stop: polkit is the better way.** The portal's account needs the right to start and stop the person units and
nothing else. A polkit rule gives it that with the portal's unit fully hardened; the root helper below works where there is no
polkitd, but costs the portal `NoNewPrivileges` and the empty capability set. Before relying on polkit, confirm on the machine
that `polkitd` runs, and check its systemd version: the rule's safety depends on systemd passing the unit name of a
`start` and `stop` to polkit and not allowing anything else through `manage-units` (a transient unit is created by
`StartTransientUnit`, a different call that carries no unit name the rule could check, and the rule below does not match it).

**The root helper**, with no sudoers wildcard: install
`crates/canoa-host/dist/canoa-instance` as `/usr/libexec/{{ program }}-instance` (root, `0755`), add

```text
{{ program }} ALL=(root) NOPASSWD: /usr/libexec/{{ program }}-instance
```

to a sudoers file, and set `elevate = ["sudo", "-n"]` and `systemctl = "/usr/libexec/{{ program }}-instance"` under `[portal.instances.settings]`. It takes
`start|stop {{ program }}@NAME.service` and nothing else, checks NAME against the pattern above, requires the account to be in one of
its `ALLOWED_GROUPS` (set it to the portal's `groups`; with none it starts nothing), and refuses a user id below 1000 or in the
system and dynamic-user ranges (61184 to 65535, which includes `nobody`). It needs the portal's unit to leave out `NoNewPrivileges` and `CapabilityBoundingSet` (see below).

**The polkit rule**, which needs neither, in `/etc/polkit-1/rules.d/50-{{ program }}.rules` (leave `elevate` and `systemctl` out of `[portal.instances.settings]`
and the portal runs plain `systemctl`):

```js
polkit.addRule(function (action, subject) {
  if (action.id == "org.freedesktop.systemd1.manage-units" && subject.user == "{{ program }}") {
    var unit = action.lookup("unit");
    var verb = action.lookup("verb");
    if ((verb == "start" || verb == "stop") &&
        /^{{ program }}@[A-Za-z_][A-Za-z0-9._-]{0,31}\.service$/.test(unit)) {
      return polkit.Result.YES;
    }
  }
});
```

A rule cannot look at user ids or groups: the host's own refusal (of root, the system ranges, ids below `--portal-min-uid` and any
account outside the `--portal-group` groups) is what stops a unit for `postgres`, `nobody` or a person who may not sign in, and
the helper checks the same. Keep the rule's regex and the helper's pattern identical to the validator's; a test
reads this page for it.

<a id="the-pam-service"></a>
**The PAM service**, `/etc/pam.d/{{ program }}`, for SSSD:

```text
auth    required pam_sss.so
account required pam_sss.so
```

The file needs both kinds of line, and the portal's account must be able to read it:

- `auth` checks a password. Without one, PAM asks its service `other` instead, which refuses everyone on many systems.
- `account` says whether the account may sign in now. It is asked with no password each time the portal looks an account up:
  after a password, a certificate, a passkey or a password file of the portal's own, and again while a session lasts. So its rules
  hold for every way in, and an account it stops admitting loses its session. With no file, or no `account` line in it, the portal
  does not start, and says which file and what it lacks. When PAM cannot say (a module that is not there, a server that does not
  answer), the sign-in page says that signing in is not available, and the log says why, naming the file.

`account_check = "off"` asks PAM about passwords only: an account that expired then still signs in with a certificate or a passkey.

What the `account` line's module needs:

- **`pam_sss`** answers by the domain's `access_provider`. `simple` and `permit` do not look at whether the directory disabled the
  account; `ad` does, and refuses a PAM service it does not know until `sssd.conf` has `ad_gpo_map_permit = +{{ program }}`.
- **`pam_unix`** tells a process that is not root, as the portal is, about that process's own account only. For everybody else it
  cannot say, so nobody signs in. Use SSSD, give the line the option `broken_shadow` (every account it cannot read is then
  admitted, an expired one too), or set `account_check = "off"`.
- **`pam_faillock`** on an `account` line clears the account's failure count at every lookup before Linux-PAM 1.7.2, so a lockout
  never comes. There, clear the count in the `auth` part instead, and leave the module out of the `account` part:

  ```text
  auth     required                    pam_faillock.so preauth
  auth     [success=1 default=bad]     pam_unix.so
  auth     [default=die]               pam_faillock.so authfail
  auth     sufficient                  pam_faillock.so authsucc
  auth     required                    pam_deny.so
  account  required                    pam_unix.so
  ```

  An `include` of the system's own stack may bring that line in: look in the file it names.

**The slice** that bounds all the people's hosts together, `/etc/systemd/system/{{ program }}.slice`:

```ini
[Slice]
MemoryMax=24G
TasksMax=8192
```

**The person's unit**, `/etc/systemd/system/{{ program }}@.service`:

```ini
[Unit]
Description={{ name }} host for %i

[Service]
Slice={{ program }}.slice
User=%i
WorkingDirectory=~
ExecStartPre=+/usr/bin/install -d -m 0711 /run/{{ program }}
ExecStartPre=+/usr/bin/install -d -o %i -g {{ program }} -m 0710 /run/{{ program }}/%i
ExecStart=/usr/libexec/{{ program }}-session /opt/{{ program }}/{{ program }} serve --portal /run/{{ program }}/%i --portal-user {{ program }} --portal-group {{ program }}-users --portal-idle 1800 --supervised
RestrictSUIDSGID=yes
Restart=on-failure
RestartForceExitStatus=75
MemoryMax=2G
TasksMax=512
CPUQuota=200%
NoNewPrivileges=yes
PrivateTmp=yes
ProtectSystem=full
```

`/run/{{ program }}` is `0711`, so no one can list it, and each person's folder is `0710`, owned by them with the group `{{ program }}`: the
portal's account (and no one else) can reach the sockets in it. Size the limits to the machine and what a person runs; a
person's agents run inside them. `--supervised` and `Restart=` let a page ask the host to restart itself. `systemctl stop`
sends SIGTERM, on which the host ends its links and agents and closes its files before it ends (see [the host](host.md)); it
needs no `KillSignal` or `TimeoutStopSec` of its own. Keep systemd's default `KillMode`, which also reaches the host behind
the session script below. The entries every
person's host offers go in a {{ config_file }} beside the program (`/opt/{{ program }}/{{ config_file }}`); each person's own `~/.config/{{ folder }}/{{ config_file }}`
goes over it, and is what their settings are written to.

**A session bus for the person's host.** The unit has no login session behind it, so nothing gives the host a D-Bus session bus, and
the operating system's credential store (the Secret Service) is reached over one. Install `crates/canoa-host/dist/canoa-session` as
`/usr/libexec/{{ program }}-session` (root, `0755`), which the unit above starts the host through: when `dbus-run-session` is installed
(package `dbus-bin`) and no bus is set, it runs the host inside a bus of its own, so the host's environment has
`DBUS_SESSION_BUS_ADDRESS` for a bus that lives and ends with it (a socket in the unit's own `/tmp`, which `PrivateTmp=yes` keeps
private). The exit status is the host's, so `Restart=` and `RestartForceExitStatus=75` work as before. Where `dbus-run-session` is not
installed it runs the host as it is, and nothing changes: the host does not offer the system vault and `auto` keeps accounts and
remembered secrets in a sealed file. With a Secret Service daemon installed (`gnome-keyring`, whose package ships the file that makes the
bus start it) the first call that needs the store starts it, with its collection locked, because nobody's password has opened it:
the host lists the system vault as locked, and the person unlocks it in Settings by typing the password, or the vault's `unlock_with`
names a secret another vault holds (see [the host](host.md)). A bus per host, in place of `loginctl enable-linger` and the user manager
(`dbus-user-session`) for every person, costs no process while a host is stopped, leaves no account running after its person has gone,
and changes nothing about how the host is started.

**The portal's account and unit.** The account is a system account with no shell, no password and no scheduled jobs:

```sh
useradd --system --no-create-home --shell /usr/sbin/nologin {{ program }}
passwd -l {{ program }}
# and leave it out of /etc/cron.allow and /etc/at.allow, or name it in cron.deny and at.deny
```

`/etc/systemd/system/{{ program }}-portal.service`:

```ini
[Service]
User={{ program }}
Group={{ program }}-proxy
SupplementaryGroups={{ program }}
RuntimeDirectory={{ program }}-portal
RuntimeDirectoryMode=0750
ExecStart=/opt/{{ program }}/{{ program }} portal --config /etc/{{ program }}/{{ config_file }}
UMask=077
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
PrivateDevices=yes
ProtectProc=invisible
ProcSubset=pid
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectControlGroups=yes
CapabilityBoundingSet=
RestrictAddressFamilies=AF_UNIX
IPAddressDeny=any
RestrictSUIDSGID=yes
RestrictNamespaces=yes
RestrictRealtime=yes
LockPersonality=yes
MemoryDenyWriteExecute=yes
SystemCallFilter=@system-service
SystemCallArchitectures=native
```

`AF_UNIX` and `IPAddressDeny=any` are for a portal on `socket` whose accounts come through SSSD, which is reached over a Unix
socket; add `AF_INET AF_INET6` and an `IPAddressAllow=` for the directory only if PAM must reach it directly, or if `listen`
is used.

With the sudo helper, leave out `NoNewPrivileges` and `CapabilityBoundingSet=`, which stop `sudo` from working; the polkit rule
needs neither change. `pam_unix` cannot check a password under `NoNewPrivileges` at all, since it asks the setuid
`unix_chkpwd`; `pam_sss` does not, which is another reason to use SSSD. SSSD must answer with the names the portal sees:
set `use_fully_qualified_names = False` in the domain's section of `sssd.conf`, or no one's name matches a unit and a folder.

Set `kernel.yama.ptrace_scope` to 1 or more: it lets a process trace only its own descendants, so a compromised process of
the portal's account cannot attach to the portal's other processes. (Accounts cannot trace one another's anyway without
`CAP_SYS_PTRACE`, which is why it is no help between people.) The portal's group is `{{ program }}-proxy`, whose members are this account and the
proxy's user: put the proxy's user in the group `{{ program }}-proxy`, which is what lets it into `/run/{{ program }}-portal`, and not in `{{ program }}`,
which would let it into every person's folder under `/run/{{ program }}`.

**The proxy** passes the browser's address and the upgrade, over the socket. Every `proxy_set_header` the portal needs is in the
location, because a location that sets any inherits none from the server (see the trap under "Signing in by certificate"); the
last one is for the certificate method and is empty, hence not sent, when `$canoa_client_cert` is empty (leave it out and the
`map` above with the method off):

```nginx
map $http_upgrade $connection_upgrade { default upgrade; '' close; }
map $realip_remote_addr $canoa_client_cert {
    HAPROXY_ADDRESS  $http_x_client_cert;   # replace with the proxy in front of nginx, or leave the map out
    default          "";
}
server {
    server_name {{ program }}.example;
    # ... TLS ...
    location / {
        proxy_pass http://unix:/run/{{ program }}-portal/portal.sock:;
        proxy_http_version 1.1;
        proxy_set_header Host $http_host;
        proxy_set_header X-Forwarded-For $remote_addr;   # replaces what the browser sent
        proxy_set_header X-Forwarded-Proto https;
        proxy_set_header Upgrade $http_upgrade;
        proxy_set_header Connection $connection_upgrade;
        proxy_set_header X-Client-Cert $canoa_client_cert;
        proxy_read_timeout 1h;
    }
}
```

## In containers

The portal and every person's host can run in containers of one image, on Docker, Podman or Kubernetes. The portal is the image's
entry point (`portal-entry`, which becomes `{{ program }} portal`); when a person signs in it asks the engine or the cluster, through
`docker` or `kubernetes` of "The instance controller", for a container of their own, which runs `{{ program }} container-entry` and
then their host. Nothing in the image is a person's: their home is a volume (or a claim) the controller finds again by name and
label, and what the person is called and which ids are theirs come from the portal's ledger, not from an account on the machine.

The files are in `packaging/container/` of the source:

| File | What it is |
| --- | --- |
| `Containerfile` | the image: the `{{ program }}` program (built with `--features portal`), the web app, `git`, `sudo` and the libraries it runs with; `ENTRYPOINT ["{{ program }}"]`, no `USER` and no `HEALTHCHECK`, since the controller says who an instance runs as and the portal's socket is not there for a person's host |
| `build.sh` | builds it from the deps branch and the pinned Flutter image, with the network off beyond the base images and Debian's packages (see [getting started](getting-started.md#in-a-container)) |
| `compose.yaml`, `portal/` | the portal and a proxy on one engine, the portal's settings (`portal/docker.cfg`), the proxy's (`portal/nginx.conf`), the accounts a person may sign in as (`portal/directory/`) and PAM's service file (`portal/pam.d/canoa`) |
| `kubernetes.yaml` | the namespaces, the portal's service account and the `Role` that lets it manage pods, claims and secrets of `canoa-people` and nothing else, a network policy, the portal's `ConfigMap`, claim, `Deployment`, `Service` and `Ingress` |

**The image.** `/etc/passwd`, `/etc/group` and `/etc/sudoers` are links into `/run/{{ program }}/etc`, a tmpfs every container of the image
mounts, because a person's container has a read-only root and no account of the person's: `{{ program }} container-entry` writes them from
`CANOA_USER` and `CANOA_RIGHTS`, and the portal's `portal-entry` writes the portal's own (`{{ program }}`, user id 10001, and the group
`{{ program }}-proxy`, id 10002) followed by the lines of `/etc/{{ program }}/directory/passwd` and `group` that the operator mounts: the accounts a
person may sign in as, in the group `{{ program }}-users` and with ids of `min_uid` or more. The portal reads them as it reads the system's.
Signing in is PAM's: mount the service file the portal's `pam_service` names (`/etc/pam.d/{{ program }}`, for SSSD `pam_sss.so`); the one the
files carry refuses everyone, whatever they sign in with, and with none the portal does not start. Where nobody signs in with a password of
the system's (certificates, passkeys, a password file of the portal's), set `account_check = "off"` in the portal's settings instead. The image's name for the portal's account is the only user it has: a person's host
runs as user id 0 inside the container, which the user namespace maps to an id of the person's own outside, or as 1000 with `sudo` (`rights`).

**Docker and Podman.** `compose.yaml` is run from the folder that holds it (`docker compose up -d`, or `podman compose`) after
`sh build.sh --no-out`, with `CANOA_ENGINE_GID` the group id that owns the engine's socket (`stat -c %g SOCKET`) and, for another socket than
Docker's, `CANOA_ENGINE_SOCKET`. The portal gets that socket and the network `{{ program }}`, which `network = "{{ program }}"` of its settings names, so each
person's container is reached by its name there; the proxy listens on `127.0.0.1:8080` and must be behind TLS (the portal's cookies are
`Secure`). **A process that holds an engine's socket is root on that engine's host**: the portal, and whoever breaks into it, can make any
container. Give it the socket of rootless Podman of an account kept for it (`podman system service`), which also gives each person a range of
ids of their own, or of a Docker with `userns-remap` or in its rootless mode, or a proxy that lets through only containers, volumes,
images, info and version. An engine whose root is the machine's is refused before a container is made.

**Kubernetes.** `kubectl apply -f kubernetes.yaml` after naming the image and the host in it. The portal finds the cluster it runs in
(its service account's certificate authority and token, read again for each request) and makes, in `canoa-people`, a pod `canoa-p<slot>`,
a secret for its key and a claim for its home. The `Role` is `RBAC_RULES` of `canoa-containers`, and a test holds the manifest to it. Pods are
made with `hostUsers: false`, so the cluster must keep it (see "The instance controller"); the namespace takes Pod Security `baseline`, which
admits a root that a user namespace maps away, and its network policy lets only the portal's pods reach a host, on the link's port. The
portal is one replica: its sessions are in memory.

What has been run is the controllers against stand-ins of the engine's and the cluster's API, and the files above against what the
controllers expect (`cargo test -p canoa-containers --test deploy_files`). The image has not been built in CI, and neither file has been
run against a Docker, a rootful Podman or a cluster: those runs, with the real-engine tests of `canoa-containers`, are for the machine that
has one. The portal's sign-in inside the container (PAM against the mounted accounts) and the file mounts over a read-only root are among
what they show.

## Under a path prefix

The portal can share a host name with other sites, at `https://HOST/{{ program }}/` and not at the root. One setting says where:

```toml
base_path = "/{{ program }}/"   # default "/"; a leading and a trailing slash are added; words of letters, digits and -
```

The proxy passes the request's path **as it came, prefix kept**; the portal answers `404` to a path outside the prefix (and
sends `/{{ program }}` to `/{{ program }}/`). Everything the portal writes is the prefix and then its own path: the redirects, the forms' actions, the
links, the portal's pages' stylesheet, script and icon, the channels' addresses in `{{ config_file }}`, and the `<base href>` of the web
app, so that the app finds its files, `{{ config_file }}`, `manifest.json` and the portal's calls below the prefix, and the browser's
address bar stays there. The pages a portal at `/` gives are not changed by the setting.

```nginx
location /{{ program }}/ {
    # no URI after the socket: nginx then sends the path unchanged. `proxy_pass http://unix:...:/;` would cut the prefix off, and
    # every request would be answered 404
    proxy_pass http://unix:/run/{{ program }}-portal/portal.sock:;
    proxy_http_version 1.1;
    proxy_set_header Host $http_host;
    proxy_set_header X-Forwarded-For $remote_addr;
    proxy_set_header X-Forwarded-Proto https;
    proxy_set_header Upgrade $http_upgrade;
    proxy_set_header Connection $connection_upgrade;
    proxy_set_header X-Client-Cert $canoa_client_cert;
    proxy_read_timeout 1h;
}
location = /{{ program }} { return 308 /{{ program }}/; }   # optional: the portal does this too
```

The same rules as for a location at `/` hold: every `proxy_set_header` in the location (see "Signing in by certificate"). The
files the browser asks for at the root of the host, such as `/favicon.ico`, are the host's own and are not the portal's.

**The cookies.** A `__Host-` cookie must have `Path=/`, which would send it to every site on the host name. Under a prefix the
portal sets `__Secure-` cookies instead, each with `Path=` the prefix and a name that ends in the prefix's words
(`__Secure-{{ program }}.{{ program }}` for `/{{ program }}/`, `__Secure-{{ program }}.a_b` for `/a/b/`), so two portals on one host, or one at `/`, do not
read each other's: a cookie another path or the root set is not a session of this portal. Still `HttpOnly`, `Secure`,
`SameSite=Strict` and no `Domain`; with `base_path = "/"` the cookies are the `__Host-` ones they have always been.

**No `X-Forwarded-Prefix`.** The portal does not read it. The prefix is a fact of how the site is published, which the
person who sets up the proxy writes in one place; the portal needs it before any request, to name its cookies and write its
paths, and a header can only say it with a request, from whoever sent it. A portal told by a header would have to decide whom to believe
(the proxy's socket is the one connection whose headers are believed, but the loopback `listen` address is not), and a
proxy that dropped or changed it would send a cookie to the wrong path. `base_path` and the proxy's `location` say the same
thing and a mismatch is a `404`, which shows at once.

The passkey's relying party is the host name and the origins are scheme and host: a prefix changes neither, so passkeys and
pinned certificates work as they do at the root. The Office add-in's manifests are rendered for an origin, with no path, so the
add-in is for a portal at the root.

## The browser's side

With `base_path` set, every path below is under it.

| Request | Answer |
| --- | --- |
| `GET /portal/login` | the app, to anyone: the sign-in is its own screen |
| `POST /portal/login` (`method` = `password` with `user` and `password`, `certificate`, `totp` or `recovery_code` with `code`, `passkey` with `answer`, or `cancel`, as a form) | a right credential is `303 /` with the cookie (`303 /portal/certificate` for a password sign-in that carries a certificate to enrol), a step the policy finds not enough `303 /portal/login` with the pending cookie; a refusal is `401`, `403` or `503` with `Portal-Refusal`, too many failures `429` with `Retry-After`, a request the app should not make `400` |
| `GET /portal/methods` | the ways in this connection may use, as JSON; no cookie |
| `POST /portal/passkey` (the page's own origin; `for=enrol` for a signed-in person showing a passkey again) | the options for `navigator.credentials.get` as `{"options": ...}` and the cookie that names the challenge; `403` where no passkey is offered, `429` with `Retry-After` when too many challenges wait |
| `GET /portal/passkeys`, `POST /portal/passkeys` (`action` = `step`, `begin`, `confirm`, `remove`, `label` or `cancel`) | the account's passkeys and what adding one takes; show a factor again, begin (the creation options as JSON) and confirm an addition, remove or name one (signed in) |
| `GET /portal/certificate`, `POST /portal/certificate` (`action` = `enrol` or `remove`) | the certificate the browser offers and the one pinned to the account; pin or remove (signed in) |
| `GET /portal/account` | which of the portal's own pages this session may open now, as JSON (a session; else `401`): see "The person's own pages" |
| `POST /portal/logout` | ends the session and every channel it holds |
| `GET /{{ config_file }}` | the person's host, in the configuration file's format: `peer`, `method`, `os`, `user` and each entry (a `[[entries]]` table) with a `url` through the portal (`/portal/ws/entry/NAME`, `/portal/ws/control`), starting the host if it is not running |
| `GET /portal/ws/entry/NAME`, `GET /portal/ws/control` | a WebSocket to that entry or the control channel of the person's own host |
| `POST /portal/pair` `{"peer": ID}` | accepts the browser's key once it has connected and waits in the host |
| `POST /portal/handoff` | from a pending sign-in (its cookie, the portal's own page; else `401` or `403`): `200` with `Portal-Handoff: /portal/factor?handoff=STRING`, a string good once for sixty seconds, that another browser opens to go on with the same sign-in (see "Setting a code up") |
| `GET /portal/pages.css`, `/portal/pages.js`, `/portal/icon.svg` | the stylesheet, script and icon of the portal's own pages |
| `GET /office/...`, `POST /office/session` | the Office add-in, only with `office = true`: see "The Office add-in" |
| anything else, `GET` | the web app and its files, to anyone (a build's manifest, favicon and icons included), under the app's own security headers |

A page connects to an entry once, which the host turns away and remembers as waiting, asks `/portal/pair` to accept its key,
and connects again. The key stays paired in the person's home: the next visit, and a restart after an idle stop, need no new
pairing.

The bundled web app makes these calls itself. It reads `/{{ config_file }}`, sees `user` and knows it is behind a portal. A `401` from that
request shows the app's own sign-in screen, and one from `/portal/session` or from `/portal/pair` sends the browser to `/portal/login`, which is the same screen. The screen asks `GET /portal/methods`, posts the form to `POST /portal/login`, and, once a request says it is signed in (`GET /portal/session`), the app starts again as the person. Its first connection to the control
channel is turned away, so it checks `GET /portal/session` (still signed in), posts `{"peer": ID}` to `/portal/pair` with its own key
and connects again. The foot of the rail has an account circle (the person's initials) whose menu names the account and the portal, and has **Switch user**, which opens the sign-in screen, and **Sign out**, which posts `/portal/logout` and returns to it; Settings has a
**Sign-in** page, which only a page a portal served has (see "The person's own pages"). No
token is in the page: the cookie is `HttpOnly`, and `fetch` and the WebSocket send it by themselves.

## The portal's pages carry a brand

The sign-in, one-time code, passkeys and certificate pages take their name and their mark from the brand, the one the
app reads (`app/brand.json` and its icon, carried into the program at build time): the title and heading say its `name`, the mark
is its icon drawn inline (no image request, so the page's policy stays `default-src 'none'`), and the page's favicon is the same
icon at `/portal/icon.svg` (the policy gains `img-src 'self'`). The mark is drawn in the brand's `accent` on a light page and
`accent_on_dark` on a dark one. Nothing on a portal page says "{{ name }}" but through the brand.

The rest of the colours are the app's default look, light and dark by the browser's setting: the page, the card, the lines, the
text, the buttons and links (amber, `#9A5B1E` on light and `#D9A066` on dark, with the look's own text on a button), and the
colours of a notice. The crate carries a copy of them, `src/portal/brand/look.json`, written from the app's look by
`(cd app && CANOA_WRITE_LOOK=1 flutter test test/portal_look_test.dart)`; the same test, run without the variable, fails when the
copy is stale. A brand's own colours colour the mark alone.

A deployment branded otherwise sets `brand` to the path of a `brand.json`:

```json
{ "name": "Rio Mail", "icon": "art/rio.svg", "accent": "#aa2200", "accent_on_dark": "#ffb09a" }
```

`icon` is an SVG file, its path relative to the `brand.json`; `accent` and `accent_on_dark` are `#RRGGBB` (or `#RGB`) colours of
the mark; other keys are ignored. The mark's fill is read from the colour of the SVG's own fill that spells the `accent`, so that it turns
to `accent_on_dark` on a dark page: draw the icon's fill with the same colour. An icon with a `script` or `foreignObject` is
refused, and so is a file that is missing or lacks a key: the portal does not start (`brand: ...`).

The look's colours are held to a contrast by default, and `adjust_contrast = false` turns that off. With it on, the accent of the
buttons, links and focus rings is moved toward black (light page) or white (dark page) in small steps until it holds 4.5 against
the card, the text on a button is the look's own unless that has less than 4.5 on the accent (then white or black, whichever is
better), and the text of an error or success notice is moved the same way against its tint. The default look already holds it
(amber on the card: 5.05 light, 6.94 dark; the look's text on a button: 5.40 light, 7.64 dark), so nothing moves. It matters for a look
that changes. With it off, the accent and every colour of the look are used as given, whatever their contrast.

## The person's own pages

A signed-in person sets up their one-time code, adds a passkey, enrols a certificate and signs out on the portal's own pages:
`/portal/factor`, `/portal/passkeys`, `/portal/certificate` and `POST /portal/logout`. Each of those pages links to the others the
portal has, and to the app (**Continue to** the brand's name); a page for something this portal does not keep (no one-time code provider, no
passkey provider, no certificate provider with `enrol = true`) is not linked.

The app has a **Sign-in** page in Settings, shown only when a portal served it. It asks `GET /portal/account` and lists what the
portal says, each page opening in the same tab (under a prefix each `path` carries it):

```json
{"user": "alice",
 "code": {"path": "/portal/factor", "allowed": false, "set_up": false,
          "reason": "Setting up a code is not allowed from here: ask an administrator."},
 "passkeys": {"path": "/portal/passkeys", "allowed": true, "count": 2},
 "certificate": {"path": "/portal/certificate", "allowed": true, "pinned": false, "disabled": false},
 "sign_out": {"path": "/portal/logout", "allowed": true}}
```

- **The answer is the pages' own decision.** It is made with the same sign-in policy, purpose (`enrol`) and account standing the
  page uses, for the address the request came from now, so it cannot say a page is open that then offers nothing. A page the
  portal does not keep is left out of the answer.
- **`allowed: false` comes with a `reason`**, and the app shows the reason where it would show a button. The one-time code is not
  allowed when the policy has no `enrol` rule that accepts this address, when an administrator reset or disabled the code, and when
  a code is set up and the `enrol` rule asks for neither a code nor a recovery code to replace it. Passkeys are not allowed when
  the account holds none and the policy has no `enrol` rule for this address (a person who holds passkeys can always open the page
  to name or remove them). The certificate page is not allowed when no certificate is pinned and the connection carries none.
- **`set_up`, `count`, `pinned` and `disabled`** say what stands in each page: whether a code is set up (one an administrator
  disabled counts as set up), how many passkeys the account holds (`null` when they could not be read) and whether a certificate
  is pinned to the account.
- **The route is a session's alone.** With no session, or one that ended, it answers `401` and says nothing of which pages exist;
  `/portal/methods` stays the answer for a browser that has not signed in. The answer is `Cache-Control: no-store`.

## The Office add-in

With `office = true` the portal serves the add-in's task pane for the signed-in person's own host, so Outlook, Word, Excel and
PowerPoint can show the chat beside a message or a document. The add-in's folder in the repository, `clients/office/`, has the
manifests and the steps to sideload them. Off, `/office/...` is an ordinary path of the site, behind the sign-in.

| Request | Answer |
| --- | --- |
| `GET /office/taskpane.html`, `/office/dialog.html`, `/office/taskpane.js`, `/office/relation.js`, `/office/dialog.js`, `/office/icon-N.png` | given to anyone (they hold nothing of anyone's), each with the policy it needs (Office.js is the host's own file under `/office/js/`, so the two pages allow no other origin; a build made with `CANOA_OFFICE_JS=cdn` allows Microsoft's one): Office on the web may frame the task pane, the dialog keeps its link to Office (no `Cross-Origin-Opener-Policy`), the icon is `Cross-Origin-Resource-Policy: cross-origin` |
| `GET /office/app/` | the web app's page, the one the task pane frames, to a browser that holds a session (else `401`); `frame-ancestors` names the same origins as the task pane |
| `GET /office/session` | JSON, `200 {"signed_in": true, "user"}` for a browser that holds a session, else `401 {"signed_in": false}` |
| `GET /office/signin` | the Office dialog's first request: marks the browser as signing in for the dialog and sends it to `/portal/login` (the app's sign-in screen); only from this site's own page (`Sec-Fetch-Site` absent or `same-origin`, else `403`) |
| `POST /office/session` `{"handoff": STRING}` | claims the sign-in the dialog made, from this site's own page (`Origin` and `Sec-Fetch-Site` as for any post), and answers `200` with the task pane's session cookie; `401` for a string that is unknown, used or too old |

Every other route keeps its headers, `X-Frame-Options: DENY` and `Cross-Origin-Opener-Policy: same-origin` included, and its
sign-in. A path under `/office/` the add-in does not name is the site's.

**Why the sign-in is not the site's.** The session cookie is `SameSite=Strict`, which a browser does not send from inside
Outlook's page (another site), and Office on the web shows the task pane in a frame of that page. The sign-in screen cannot be
framed, so it runs in the dialog Office opens, a window of its own that shares no cookies with the frame. What can cross is a
string, which Office carries from the dialog to the pane. So:

1. The dialog goes to `/office/signin`, which sets `__Host-canoa-office` (`SameSite=Strict`, ten minutes) and sends the browser to
   the sign-in page. While that cookie is held, no page of the portal sends `Cross-Origin-Opener-Policy` (Office refuses a message from
   a dialog whose pages do).
2. A sign-in that passes every step the policy asks, by any method, finds the cookie and opens no session. It keeps the account,
   the steps passed and the time of its code in memory (`office_handoff_seconds`, one claim, at most `max_sessions_per_user` for
   one account), clears the cookie and ends at `/office/dialog.html#done=STRING`, which sends the string to the pane.
3. The pane's frame posts the string to `POST /office/session`. The portal opens a session with what the sign-in recorded, asks
   the policy about it again from the address this request comes from (an account that is gone, or a method no longer accepted
   from there, gets nothing) and sets `__Host-canoa-pane`, `Secure; HttpOnly; Path=/; SameSite=None; Partitioned`: a third-party
   frame carries it, and a browser that blocks third-party cookies keeps one for this top-level site alone. It names a session as
   `__Host-canoa` does; a request holding both is the site's.

A state-changing request never relied on `SameSite`: each `POST` and WebSocket upgrade checks `Origin` and `Sec-Fetch-Site`, and
`/{{ config_file }}` refuses a request the browser says crossed sites, so the `SameSite=None` cookie opens nothing a cross-site page could use. Safari
and WKWebView block third-party cookies, and a pane in them is expected to ask for the sign-in again at once.

## What to know

- A host nobody has a channel open to stops after `idle_seconds`, but only when it says it is idle: a turn, a terminal or a
  program that is running, or a session left going, keeps it up whether or not a page is open, and what it is running goes on.
  When it does stop, so does what it was running. A terminal ends with the control channel that opened it.
- A person's host is started once, however many requests come together, and given `start_seconds` to answer.
- The page of a person whose host is stopped says "Starting your host" once that first request has waited a second and a half, asks again every 2 seconds for up to 90 seconds when the portal answers `503` or the request fails, and then offers Try again; it no longer opens the app as if no host served it.
- Kerberos tickets for the person's processes are not provided by the portal.
- The control channel can change a person's own {{ config_file }} sections and uploads; it is the person's own account that does it.
- The same browser key holds `store.programs` and `accounts`: from the app the person installs, updates and removes agent
  programs in their own programs folder and signs in to providers, with the sign-in's typed answers sealed to the browser's
  key. Both run code as that person, which is what their sign-in already allows; neither reaches another person's host.
- The portal opens no PAM session, so nothing makes a home directory: it must exist before the person's first sign-in.

## Before turning it on

A checklist for the machine, in order:

1. **Homes.** Make each person's home before their first sign-in (`pam_mkhomedir` or `oddjob-mkhomedir` in a login service, or by
   hand): the unit's `WorkingDirectory=~` fails without it.
2. **Groups.** Create the sign-in group (`{{ program }}-users`), put the people in it, and name it in the portal's `groups`, the
   unit's `--portal-group` and the helper's `ALLOWED_GROUPS`.
3. **SSSD.** `use_fully_qualified_names = False`, and `id NAME` answering for a person from the portal's account.
4. **Polkit.** Confirm `polkitd` runs and note `systemctl --version`; check that the rule starts `{{ program }}@NAME.service` for the
   portal's account and nothing else (`systemctl start {{ program }}@root.service` must be refused). Use the helper if there is no
   polkit, with the changes above.
5. **The directory's lockout policy.** Read the domain's password policy and set the limits below its threshold.
6. **Hardening.** The portal's unit, the slice, the unit's limits, `ptrace_scope`, the account without shell, password or jobs.
7. **The proxy** reaches the portal's socket and sets `Host`, `X-Forwarded-For` and `X-Forwarded-Proto`.
