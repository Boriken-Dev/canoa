# canoa-host

[![Version](https://img.shields.io/crates/v/canoa-host.svg)](https://crates.io/crates/canoa-host)
[![Rust version](https://img.shields.io/crates/msrv/canoa-host.svg)](https://crates.io/crates/canoa-host)
[![License: MPL-2.0](https://img.shields.io/badge/license-MPL--2.0-blue.svg)](https://github.com/Boriken-Dev/canoa/blob/main/LICENSE)
[![Docs](https://img.shields.io/docsrs/canoa-host)](https://docs.rs/canoa-host)
[![CI](https://img.shields.io/github/actions/workflow/status/Boriken-Dev/canoa/test.yml)](https://github.com/Boriken-Dev/canoa/actions/workflows/test.yml)

**Serves the agents canoa.cfg names to keys you paired, on this machine's loopback unless a `listen` says otherwise.** An entry is a
program that speaks the Agent Client Protocol on its standard streams, or a Guatiao `agent_provider` from a library or
from a source such as Python's, served through `coqui-acp-provider`'s facade. Each entry listens on a WebSocket of its own; a client proves a key the trust
store accepts, and every message after that is sealed in the session the proof ended in. See the
[documentation](https://boriken-dev.github.io/canoa/host/).

## Features

- Stdio ACP agents and Guatiao agent providers, one `canoa.cfg` entry each, a fresh process per connection.
- A provider written in Python, Lua, JavaScript, Rhai or WebAssembly through its Guatiao source, and a provider built from
  a `settings` table checked against its schema. Settings reach the provider's process on its standard input, never its
  command line.
- The in-band proof only, by Noise or WebCrypto, the method of this user's identity: no connection reaches an agent without a paired key, and a removed key loses its link
  within about a second.
- Loopback only. A proxy that ends TLS can carry it further, since the proof does not depend on TLS.
- A command-line tool with no ACP, such as Pi, from one `[host.tools]` entry: rules in canoa.cfg turn its JSON lines into
  ACP updates and its questions into permission requests, and each session opens by saying what the tool does unasked.
- A client cannot have the host start a program: a stdio MCP server in `session/new`, and `_meta`, never reach a stdio agent.
- Per entry: working roots a session's `cwd` must be under, the paired keys that may use it, and how many at once.
- Canoa's web app, served beside the entries from a directory or built in: only the site's files, under a
  Content-Security-Policy that lets the page connect to this host's entries alone, with the list at `/` and the brand's configuration file's name (`/canoa.cfg`, in that file's format) naming them
  for the page to fill in; plain HTTP on loopback, HTTPS beyond it.

## Installation

Not published: its git dependencies are not released. Build it from the repository:

```sh
cargo build --release -p canoa-host
```

| Feature | Adds | Needed for | Default |
| --- | --- | --- | --- |
| `web` | the site `CANOA_WEB_DIST` names at build time, built into the binary | serving the web app with no directory | off |

```sh
(cd app && flutter build web --release --csp --no-web-resources-cdn)
CANOA_WEB_DIST="$PWD/app/build/web" cargo build --release -p canoa-host --features web
```

`CANOA_WEB_DIST` must be absolute; with `web` on and no site there, the build stops, `--all-features` included.

`CANOA_OFFICE_JS` is `bundled` (the default) or `cdn`. Bundled, the host carries Office.js and the files its pane loads, byte for byte as the OfficeDev/office-js repository publishes them, with that repository's `LICENSE.md` (`tools/office_js.json` pins the commit and each file's SHA-256; `build.rs` reads them from the deps branch's `cdn/office-js/`, named by `CANOA_DEPS`, the checkout, or `CANOA_OFFICE_JS_DIR`, the folder itself, and stops on a missing or different file), the pages name `js/office.js` and the pages' policy allows no origin but the host's own. `cdn` carries nothing and the pages name Microsoft's address, whose one origin the policy of the task pane and the dialog then allows. `python app/tool/build.py desktop --office-js cdn` sets it.

## Third-party notices

The host carries the Microsoft Office JavaScript (Office.js) API Library, unmodified, under Microsoft's license terms, which it serves at `/office/js/LICENSE.md`. Microsoft is not responsible for maintaining, updating or supporting Canoa. See `THIRD_PARTY_NOTICES.md` at the root of the repository.

## Quick start

```toml
# canoa.cfg
[host.agents.claude]
harness = "claude"                 # the installed claude, served by the host itself; "codex", or an outside acp_harness provider's id with library or source
listen = "127.0.0.1:7801"
working_roots = ["/home/me/src"]

[host.providers.echo]
library = "echo_provider.so"
provider = "echo_provider"
listen = "127.0.0.1:7802"

[host.providers.python]
source = "libguatiao_source_py.so"
provider = "acp_echo_echo"
[host.providers.python.source_settings]
dirs = ["python/echo"]
paths = ["python/guatiao", "python/coqui_acp_provider"]
```

```sh
canoa serve            # one JSON line per entry: name, kind, url, its provider id and title when it has them, this host's peer id and its method
canoa peers            # a client that connected once is waiting
canoa accept <PEER>    # pair it, after comparing the id with the one the client shows
```

To try `serve` with nothing else installed, `cargo build -p canoa-host --examples` builds `stdio_agent`, a small ACP agent that echoes prompts: name its path as an entry's `program`.

The library reads the same file:

```rust
let config = canoa_host::Config::from_str_in(
    "[host.agents.echo]\nprogram = \"stdio_agent\"\n",
    std::path::Path::new("."),
)?;
assert_eq!(config.entries[0].name, "echo");
# Ok::<(), canoa_host::ConfigError>(())
```

## Command line

```text
canoa serve [--config FILE] [--until-stdin-closes] [--allow-empty] [--method noise|webcrypto] [--web [DIR]] [--web-listen ADDRESS]
canoa check [--config FILE] [--format text|json]
canoa id [--method noise|webcrypto]
canoa peers [--format text|json]
canoa accept PEER
canoa revoke PEER
canoa pair [--listen ADDR] [--timeout-seconds N] [--until-stdin-closes] [--method noise|webcrypto]
canoa provider (--library FILE | --source FILE) --provider ID [--working-root DIR]... [--max-sessions N]
                    [--directory DIR] [--settings-on-stdin]
```

`serve --until-stdin-closes` is for a program running the host as its child, such as Canoa's desktop app: when its input
closes, the host ends every agent it started, then itself. `pair` shows a PIN that a native client, such as
`canoa pair --join`, uses to pair; it refuses a browser unless `--origin` names it, and a browser may instead pair by connecting once and being accepted. `--method` names
the identity's method; without it, the one this user has, or the default for a new one. `serve --web` serves the web app
on `127.0.0.1:7800` too, from `DIR`, `[host.web]`'s `dir` or the site built in, and prints `{"web": URL}` after the
entries. `serve` prints `{"ready": true, ...}` last, once up; `--allow-empty` runs it with nothing to serve when canoa.cfg names nothing or does not exist.

Only one host runs on a home: a second `serve`, or Canoa's desktop app, says which is running and does not start. A lock
in the home decides, which a holder gives up however it ends.

Exit status: 0 success, 1 the operation failed, 2 the invocation or canoa.cfg was wrong, 3 another host holds this home.

## API overview

| Module | Purpose |
| --- | --- |
| `config` | the `[host]` table of canoa.cfg |
| `serve` | binding every entry and serving connections |
| `provider` | one Guatiao provider as an ACP agent on standard input and output |
| `peers` | listing, accepting and removing keys |
| `web` | serving the web app and the list of entries |

## What it trusts

- **A paired key** reaches its entries' agents, which act with this user's rights as far as each agent lets them.
- **A provider library** is native code: loading it runs it, with this user's rights, in the process serving that
  connection. It is trusted as fully as a program you run, and so is whoever can write it or its directory.
- **A provider source** runs code and loads more: for Python, the interpreter the system or `import_dirs` finds, its
  `site-packages`, and every directory and manifest its settings name; with `isolation = "inherit"`, which `serve` logs
  as configuration, the host's `PYTHONPATH` too. On Windows, when the narrow search leaves an import the source names missing,
  such as `python3.dll`, it is looked for in `import_dirs`, the working directory and on `PATH` as well. What it prints
  goes to the host's log, never to the client.
  The source declares the settings it reads: an entry's `source_settings` naming another key is refused, and a source file
  that declares none is not added.
- **A stdio agent** is the program the file names, found as the operating system finds a command.

## Development

```sh
export CANOA_WEB_DIST="$PWD/crates/canoa-host/tests/site"   # the site --all-features builds in
export CANOA_DEPS=<a checkout of the deps branch>           # Office.js, which the add-in carries (CANOA_OFFICE_JS=cdn needs none)
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
CANOA_TEST_PYTHON=python3 cargo test -p canoa-host --test python_source
```

The last builds Guatiao's Python source against the Python it names, which needs its shared library, and serves
coqui-acp's Python echo provider through one entry. Without `CANOA_TEST_PYTHON` that test is ignored.

### Releasing

Not released; see the repository's [CHANGELOG](https://github.com/Boriken-Dev/canoa/blob/main/CHANGELOG.md).

## License

MPL-2.0; see [LICENSE](https://github.com/Boriken-Dev/canoa/blob/main/LICENSE).
