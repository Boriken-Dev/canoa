# `canoa-ffi` — API header

Header-file-style reference for the `canoa-ffi` crate: the C ABI an application uses to run the Canoa host inside its own process, so it can be used without reading the source. Development documentation lives with the source at <https://github.com/Boriken-Dev/canoa>.

MSRV Rust 1.100. Version `0.0.0-alpha.0`, not published (`publish = false`). A `cdylib` (`canoa_ffi.dll`, `libcanoa_ffi.so`) and an `rlib`. It depends on `canoa-host`, `guatiao` and `guatiao-intake`, `clap`, `serde`, `serde_json`, `tracing`, `tracing-subscriber`, and `rustix` on Unix or `windows-sys` on Windows. It builds with `panic = "unwind"` and refuses to build otherwise.

| Feature | Adds | Default |
| --- | --- | --- |
| `web` | `canoa-host`'s feature: the site `CANOA_WEB_DIST` names at build time, built in | off |

The only consumer is the app's plugin, `app/native`, whose `lib/canoa_native.dart` declares these functions; `app/test/host_library_test.dart` holds its status table and ABI version to the ones here. Unsafe code is in `src/exports.rs` and `src/platform.rs` alone, which a test checks.

## The C ABI (`canoa_ffi::exports`)

Starting the host through the ABI marks the process with `canoa::network::run_as_program()`. The host uses `batey-net` networks internally.

```c
uint32_t canoa_ffi_abi(void);                                                      // ABI_VERSION, 5; refuse any other
int32_t  canoa_ffi_job_start(const uint8_t *request, size_t len, uint64_t *out_job);
int32_t  canoa_ffi_job_read(uint64_t job, uint8_t **out_text, size_t *out_len);
void     canoa_ffi_text_free(uint8_t *text, size_t len);
int32_t  canoa_ffi_job_stop(uint64_t job);
int32_t  canoa_ffi_job_free(uint64_t job);
int32_t  canoa_ffi_dart_api(const void *table);                                    // Dart's NativeApi.initializeApiDLData, before a link names a port
void     canoa_ffi_dart_forget(void *token);                                       // gives up one canoa_ffi_dart_api; a NativeFinalizer's callback
int32_t  canoa_ffi_link_open(uint64_t job, const uint8_t *entry, size_t entry_len, int64_t notify_port, uint64_t *out_link);
int32_t  canoa_ffi_link_secret(uint64_t job, uint8_t *out, size_t len);            // len must be 32 (LINK_SECRET_LEN)
int32_t  canoa_ffi_link_send(uint64_t link, const uint8_t *message, size_t len);
int32_t  canoa_ffi_link_read(uint64_t link, uint8_t **out_text, size_t *out_len);
int32_t  canoa_ffi_link_close(uint64_t link);
int32_t  canoa_ffi_peer_key(const uint8_t *home, size_t home_len, uint64_t *out_key);   // null and 0: this user's home; reads or creates identity-noise
int32_t  canoa_ffi_peer_id(uint64_t key, uint8_t **out_text, size_t *out_len);     // "sha256:" and 64 hex digits
int32_t  canoa_ffi_peer_spki(uint64_t key, uint8_t *out, size_t len);              // len must be 44
int32_t  canoa_ffi_peer_prove(uint64_t key, const uint8_t *expected, size_t len, uint64_t *out_run);
int32_t  canoa_ffi_peer_pair(uint64_t key, const uint8_t *pin, size_t len, uint64_t *out_run);
int32_t  canoa_ffi_peer_step(uint64_t run, const uint8_t *received, size_t len);   // null and 0: the first step
int32_t  canoa_ffi_peer_take(uint64_t run, uint8_t **out_text, size_t *out_len);   // the next message to send; null, 0 when none
int32_t  canoa_ffi_peer_proved(uint64_t run, uint8_t **out_text, size_t *out_len); // the proved or learned id; null, 0 until then
int32_t  canoa_ffi_peer_failure(uint64_t run, uint8_t **out_text, size_t *out_len);
int32_t  canoa_ffi_peer_session(uint64_t run, uint64_t *out_session, uint8_t *out_spki, size_t spki_len); // spki_len must be 44
int32_t  canoa_ffi_peer_seal(uint64_t session, const uint8_t *message, size_t len, uint8_t **out_text, size_t *out_len);
int32_t  canoa_ffi_peer_open(uint64_t session, const uint8_t *record, size_t len, uint8_t **out_text, size_t *out_len);
int32_t  canoa_ffi_peer_close(uint64_t session, uint8_t **out_text, size_t *out_len);
int32_t  canoa_ffi_peer_agree(uint64_t key, const uint8_t *point, size_t point_len, uint8_t *out, size_t out_len); // both 32
int32_t  canoa_ffi_peer_free(uint64_t handle);                                     // a key, a run or a session
int32_t  canoa_ffi_child_main(void);
```

| Status | Name | Meaning |
| --- | --- | --- |
| 0 | `STATUS_OK` | done |
| 1 | `STATUS_BAD_ARGUMENT` | a pointer null, misaligned or an alias of another, an out-parameter inside the request, a length too long, a request this library does not read |
| 2 | `STATUS_UNKNOWN_JOB` | no job has that number, or it was freed |
| 3 | `STATUS_FAILED` | a thread for the job could not be started, or this application's own executable cannot be found to run the host's process starter |
| 4 | `STATUS_PANIC` | the library panicked in this call |
| 5 | `STATUS_UNKNOWN_LINK` | no link has that number, or it was closed |
| 6 | `STATUS_NO_ENTRY` | the job is no `serve` yet, its host serves no entry of that name, or it is stopping |
| 7 | `STATUS_BUSY` | a link holds 64 MiB of unsent messages: send again once the host has taken some |
| 8 | `STATUS_ENDED` | the link has ended from either side: read what is left, then close it; for `canoa_ffi_peer_open`, the record was the peer's close |
| 9 | `STATUS_UNKNOWN_PEER` | no key, run or session has that number, it was freed, or it is of another kind than the function takes |
| 10 | `STATUS_REFUSED` | a step, record or point was refused: a run that failed accepts nothing more (its `canoa_ffi_peer_failure` says why), a session given a record that is not the next one or was altered ends, and `canoa_ffi_peer_agree` answers only a point some proof by that key proved |

- **No function blocks** but `canoa_ffi_dart_forget`, which waits for a post in flight (a few microseconds), and `canoa_ffi_peer_key`, which reads or creates one small file, none calls back (a port named at `canoa_ffi_link_open` is posted a message from a thread of the link's own, which runs no application code), and no panic crosses: each body runs under `catch_unwind`, and each out-parameter that is non-null and aligned is written first with its empty value (0, null, 0), whatever else the call refuses; an `out_job` inside the request is refused unwritten. Call them from any thread.
- **A job is one `canoa` command**, on a thread of its own, numbered from 1; a number is never used twice, and a stale or invented one is `STATUS_UNKNOWN_JOB`.
- `canoa_ffi_job_start`: `request` is UTF-8 JSON, read only during the call, unknown keys refused:

| Key | Value | Default |
| --- | --- | --- |
| `args` | the command line without the program's name, as the command line takes it (the brand's `program`, `canoa` by default) (see `crates/canoa-host/AGENTS.md`) | required |
| `home` | the directory of the identity, trust store and lock | this user's home |
| `holder` | what `serve` calls itself to another host that finds its home held | `an application` |
| `program` | what runs the host's own `provider`, `tool`, `launch`, `mcp-bridge` and `hook-forward` | this application, with the brand's child flag first (`--<program>-child`, `canoa::brand::CHILD_FLAG`; `--canoa-child` in the default brand) |
| `program_args` | what goes before the subcommand on `program`'s command line; only with `program` | none |

- `canoa_ffi_job_read`: what the job has said since the last read, `{"out": [line...], "err": [line...], "dropped": n, "exit": status or null}`, which `canoa_ffi_text_free` frees with the same length. `out` is what `canoa` prints on standard output, `err` what it says on standard error. `dropped` counts lines lost past 4096 unread of a kind, the oldest first. `exit` is set once the command has ended and has given up all it held, a home's lock, its databases and its addresses included (a `serve` answers within 7 s of the stop whatever is busy, and then says on `err` what it left); a command line `clap` refuses is status 2, a panicked command 101.
- `canoa_ffi_job_stop`: closes the job's input. `serve --until-stdin-closes` then ends every listener, link and agent, and `pair --until-stdin-closes` gives up. It returns at once; `exit` says when the job has ended. A command with no such flag does not hear it.
- `canoa_ffi_job_free`: forgets the job, closing its input first. A job still running goes on to its end with nobody reading it.
- `canoa_ffi_link_open`: a connection to entry `entry` (UTF-8) of the `serve` job `job` runs, inside this process: no proof, no trust store, no sealing, and the entry's `peers` list is ignored, since only this process can call it. The entry serves it as a paired key's connection, its agent starting on the first message. Two threads of the link's own move messages, so no call blocks. `canoa_ffi_link_send` copies one ACP message and queues it in order (a worktree request goes first, as `_canoa/worktree/*`); `canoa_ffi_link_read` takes `{"messages": [text...], "closed": bool}`, the host's side holding 1024 unread before it waits; `canoa_ffi_link_close` ends the link and its agent. Stopping the job closes every link, which then read `closed`.
- `notify_port` of `canoa_ffi_link_open`: 0 leaves the application to poll `canoa_ffi_link_read`. A Dart port (`SendPort.nativePort`) is told instead: a thread of the link posts the link's number, as one 64-bit integer, each time the link goes from nothing unread to something and when it ends, so one read after each post takes everything and no timer is needed. It needs `canoa_ffi_dart_api` to have succeeded first, with the table `NativeApi.initializeApiDLData` holds (`STATUS_BAD_ARGUMENT` for a null or misaligned table, a major version other than 2, or one with no `Dart_PostInteger`); a link opened with a port before that is `STATUS_BAD_ARGUMENT`, never a link that cannot wake. The post is `Dart_PostInteger`, called from the link's own thread, which Dart allows from any thread while the virtual machine lives; a closed port makes it a no-op. Dart allows no post after its `Dart_Cleanup`, so each successful `canoa_ffi_dart_api` is matched by one `canoa_ffi_dart_forget` (the app attaches it as a `NativeFinalizer` to its `CanoaNative`, which Dart runs at the latest when the isolate group shuts down, before the machine is torn down): the last one returns once any post in flight has finished and stops all later ones, and a link opened with a port after that is `STATUS_BAD_ARGUMENT`. Version 5 added the `canoa_ffi_peer_*` functions and `STATUS_UNKNOWN_PEER` and `STATUS_REFUSED`. Version 4 added `canoa_ffi_dart_api`, `canoa_ffi_dart_forget` and the `notify_port` parameter.
- `canoa_ffi_link_secret`: writes the 32-byte secret the `serve` job's host minted for the links of this process, so the application can answer the host's secret prompts bound by it (`link-hmac-sha256`, `coqui_acp::secret::LinkKey`). The secret goes over no wire and to no agent, and is the application's to keep in memory only; the host drops it when the job ends. Statuses: `STATUS_OK`; `STATUS_BAD_ARGUMENT` for a null `out` or a `len` other than 32, with nothing written; `STATUS_UNKNOWN_JOB` for a number no job has (or a freed one); `STATUS_NO_ENTRY` for a job that is no `serve` yet, has ended or whose host has no secret; `STATUS_PANIC`. Every status but `STATUS_BAD_ARGUMENT` leaves `out` zeroed. Only the links this function's job opens are bound by it, a connection with a relay never is.
- `canoa_ffi_child_main`: this process as the host's own `provider`, `tool`, `agent`, `launch`, `mcp-bridge`, `hook-forward` or (Unix) `spawner`, from the process's command line, whose first argument is `--canoa-child` (`jobs::CHILD_FLAG`). Anything else is status 2. It returns the status to exit with, and is called before the application starts anything of its own.

## The application's peer key

The desktop application proves and pairs to hosts over the network with the Noise key of its home, `identity-noise` (`canoa_host::Home::noise_identity`; the same key a host of that home proves with when its method is Noise, so one computer has one id). It is read or made by `canoa_ffi_peer_key` and never writes the home's method file, so a home that records `webcrypto` keeps its own key and its paired clients. The library is a state machine over byte buffers: the application opens the connection itself (its own sockets, proxy and certificates), sends each message a run queues and hands the run each message that arrives. The proof, the pairing and the sealed records are `coqui-peer-noise`'s own (`Noise_XX_25519_AESGCM_SHA256`, its `PROTOCOL.md`); no format is written here and nothing crosses the ABI as JSON.

- **Handles.** Keys, runs and sessions are numbers of one space, never used twice; a stale or invented one, or one of another kind than the function takes, is `STATUS_UNKNOWN_PEER`. At most 16 keys, 16 runs and 256 sessions are live at once (`STATUS_BUSY`). `canoa_ffi_peer_free` forgets any of them.
- **The private key never crosses.** The one thing computed with it for the application is X25519 (`canoa_ffi_peer_agree`) with the 32-byte point of a host some proof by that key proved in this process (the last 32 bytes of the `SubjectPublicKeyInfo` `canoa_ffi_peer_session` wrote); any other point, and a result of all zeros, is `STATUS_REFUSED`, so the key is no Diffie-Hellman oracle. The result is the application's to use for a binding and drop (`canoa_host::noise_agreement` is the same operation inside the host).
- **A proof.** `canoa_ffi_peer_prove(key, expected)` pins the host's id (`sha256:` and the digest in hex). Call `canoa_ffi_peer_step` with null first, send what `canoa_ffi_peer_take` gives until it gives none, then step with each message the host sends. After the second step the run holds the proven id (`canoa_ffi_peer_proved`) and, once, a session (`canoa_ffi_peer_session`: its number and the host's 44-byte key); the third message is still to be sent, and the host decides afterwards, so a key it has not accepted sees its link end, not a failed proof. A host that proves another key is `STATUS_REFUSED` at the second step.
- **A pairing.** `canoa_ffi_peer_pair(key, pin)` runs the PIN pairing the same way; a pairing ends with the host's id from `canoa_ffi_peer_proved`, learns no session (`STATUS_NO_ENTRY`), and a refusal reads `The pairing was refused: wrong-code` (or `expired`, `exhausted`, `throttled`, `denied`, `disabled`, `refused`) from `canoa_ffi_peer_failure`. What a refused pairing still has to send the host can be taken after the refusal. A text that is no peer id or PIN is `STATUS_BAD_ARGUMENT` and starts nothing.
- **A session.** One message is one record, in call order: `canoa_ffi_peer_seal`, `canoa_ffi_peer_open` (`STATUS_ENDED` for the peer's close, `STATUS_REFUSED` for a record that is not the next one, which ends the session), `canoa_ffi_peer_close` for the record that ends this direction.
- Bytes the library gives (`out_text`, `out_len`) are boxed and freed by `canoa_ffi_text_free`; a call with nothing to give leaves them null and 0. The pointer rules are the older functions': each cell that can be written is written first, a null, misaligned or aliased cell is `STATUS_BAD_ARGUMENT`, and so is a cell inside a range the call reads, left unwritten. The application should wipe the PIN and any agreement it holds when done.

## What a long command changes in this process

The first command in a process installs a `tracing` subscriber writing to the log (`CANOA_LOG` as in `canoa`, default `info`), which is delivered to every running `serve` and `pair` as `err`. The first `serve` or `pair`, and only those, also:

- puts this process's standard error on a pipe a thread reads for good, delivered the same way, so that an agent inheriting it is heard and never blocks. What the application itself writes to standard error goes there too, and no longer reaches where it went before;
- on Windows, gives a process with no console one made with no window, by attaching to a helper's, so that a console program it starts opens no window of its own.

- on Unix, sets `SIGPIPE` aside when the application left it as the system gives it, as a Rust program's `main` does, so that writing to an agent that has died is an error and not the application's end; a handler of the application's own stays.

The console comes before the pipe: attaching to one replaces the standard handles of a process started with none, as Explorer starts an application. These stay for the life of the process; stopping a host does not undo them, and the library is never to be unloaded, since its threads run on in it.

## guatiao's functions

The library also exports the C functions of `guatiao` (the value model, schemas, the wire encoding) and of `guatiao-intake` (forms, paths, the flat store): every `guatiao_*` and `guatiao_intake_*` of those crates' own headers (`guatiao.h`, `guatiao_intake.h`), at the revision `Cargo.toml` names, by the same signatures. This crate calls neither; it links both (`use guatiao as _;`, `use guatiao_intake as _;`) so that the file is the one place the app's Dart packages `guatiao`, `guatiao_intake` and `guatiao_flutter` find them in. The app hands the file to them once, at its start (`useLibrary` of `package:guatiao/ffi.dart`), and their own build hook is turned off in `app/pubspec.yaml` (`hooks: user_defines: guatiao: build: false`), so no second copy of guatiao is built or shipped.

- **No feature beyond the host's.** guatiao's `regex` is off, as in the host: a schema's `pattern` is carried and not checked by a form drawn in the app.
- **No function of this crate's changes.** `canoa_ffi_abi` stays 5: the functions added are guatiao's own, and none of this library's changed.
- **The Dart packages and this library are two revisions of one project.** `app/pubspec.yaml` names guatiao's Dart packages at one commit and `Cargo.toml` the crates at another (the host's); the C functions the packages call must be among those the older crates export. `app/test/guatiao_library_test.dart` looks each one up in the built file.
- **Seen in the built file** with `llvm-objdump -p canoa_ffi.dll` (the export table; `nm -D` on Linux, `nm -gU` on macOS, where the library is the static archive `libcanoa_ffi.a` linked whole with `-force_load` into `canoa_native.framework`): the same `guatiao_*` names, with or without the two `use` lines, since `canoa-host` links the crates already; the lines keep that true if the host stops using them.

## Started by a browser

A browser starts a native messaging host with the extension's origin (`chrome-extension://ID/`) as its first argument and no way to name a command. `jobs::starts_as_child` is true for that as it is for `--canoa-child`: the runners' entry files (`child_entry.cpp`, `child_entry.cc`, the macOS load-time hook) call `canoa_ffi_child_main` before any window, and `child_main` runs the hidden `native-host` command with the origin, which relays the extension to the host of the home. Like the other child commands it is refused as a job.

## Accounts as jobs

`canoa accounts list|add|login|remove` (see `canoa-host`'s header) run as jobs like any command that changes nothing about the process, with `home` naming the host's directory, where the accounts keep their state and, with `[secrets] accounts = "file"`, the sealed file with their logins.

- `args`: `["accounts", "add", NAME, "--harness", ID, "--method", METHOD, "--format", "json", "--until-stdin-closes", "--config", FILE]`. With `--format json` the job's `out` carries one JSON object per line: `{"say": TEXT}`, `{"open_url": {"url", "user_code", "expires_ms"}}` for a page to open and the code to confirm there, and at the end `{"account": {"name", "harness", "kind", "id", "label", "checked"}}`. `list --format json` prints `{"name", "harness", "kind", "id", "state", "revision", "expires_at"}` per account.
- `canoa_ffi_job_stop` cancels a sign-in (`--until-stdin-closes`): the provider kills what it started and the job ends with status 1.
- **A job cannot take a typed secret.** Its front answers `ask` with nothing, so a login method that asks for a code or a key (Claude's, an API key) fails the job with status 1 and the account is not made; no credential is read from anywhere else. A method that only shows a page and waits (Codex's `chatgpt-device`) works; Codex's `chatgpt` also asks for the address the browser ended on, which this front answers with nothing, so it finishes only when the browser reaches the host itself. The C ABI has no input for one and gains none: the app adds an account through the host's control channel (`accounts/add`, over `canoa_ffi_link_open` with the entry `@control`), which puts each form to it sealed under the link's secret (`canoa_ffi_link_secret`); these jobs serve listing and the methods that never ask.

## Environment variables

| Variable | Effect | Default |
| --- | --- | --- |
| `CANOA_LOG` | what to log, a `tracing` filter | `info` |
| `CANOA_HOST_LOG` | a file the log is appended to as well | none |
| `CANOA_WEB_DIST` | at build time, with feature `web`: the absolute directory of the site built in | none; the build stops without it |

## Gotchas

- `provider`, `tool`, `agent`, `launch`, `mcp-bridge` and `hook-forward` are refused as jobs, status 2: they change the process they run in (its directory, its standard input, its end), so they run only as a process of their own, through `--canoa-child`. The app runs Claude and Codex that way, as `--canoa-child agent claude|codex`.
- On Linux and macOS, while the Dart side has a process of its own running, Dart's process handling collects any child of the application's process that ends, so a child the host started itself would have no status to read (a worktree request's `git` failed as if it had run too long) and a stop could signal a process id already collected. Hosting therefore starts the host's own process starter, `<program> spawner` (`canoa_host::spawn`): every job installs it (a job's `program` is what runs it, else this application with `--canoa-child`; the executable not being found is `STATUS_FAILED`, never a quiet fallback), and it starts at the first child's start (again if it ended). Every agent, provider, tool, hook and `git` the host starts is a child of it, not of the application, and it keeps each uncollected until the host collects it. The starter's command is prepared so that it starts with `SIGCHLD` at the default (an ignored disposition outlives `exec`), whatever program runs it, and `canoa_ffi_child_main` does the same. The starter ends every child it holds when the application ends, a crash included. `canoa_ffi_child_main` puts `SIGCHLD` back to the default, since an application that ignored it would have the starter's children collected as they end. Nothing changes on Windows.
- `held` naming the application's own process is an earlier host of its own that was given up on before it ended: the app waits it out and starts again.

- The application's executable has to take `--canoa-child` before it starts anything else, or `canoa_ffi_child_main` is never reached. `app/native` adds that entry to the runner on Windows and Linux; on macOS it is a load-time entry in this crate, which has not been run.
- The first argument is what decides: a host started with `program` names its own, and `--canoa-child` is not added.
- If the process dies, agents on Windows end with it (each is in a job object); on Unix each sees its standard input close, and most then exit.
- A thread waiting for a peer to finish a WebSocket upgrade can outlive `exit`; it holds neither the home, an address nor anything of the host.
