# canoa-agentic-host

Bohío's environments for Canoa: a Bohío node (`bohio`), and a machine reached over the secure shell (`ssh`), each offered through `agentic-host-bohio` as a provider of Canoa's `environment` kind.

Not published; `canoa-host` depends on it and offers its libraries from `bundled.rs`.

Every export is listed in [`AGENTS.md`](AGENTS.md).

## Development

```sh
cargo test -p canoa-agentic-host --features native
```

The tests that need a private `sshd` or a `bohio` program are ignored where there is none (`AGENTS.md` says how to run them).

## License

MPL-2.0; see [LICENSE](../../LICENSE).
