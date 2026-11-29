# canoa-agentic-host

Bohío's environments for Canoa: a Bohío node (`bohio`), and a machine reached over the secure shell (`ssh`), each offered through `agentic-host-bohio` as a provider of agentic-host's `environment` kind. This machine (`local`) is the host's own, from `agentic-host-bohio`.

Not published; `canoa-host` depends on it and offers its libraries from `bundled.rs`.

Every export is listed in [`AGENTS.md`](AGENTS.md).

## Development

```sh
cargo test -p canoa-agentic-host
```


## License

MPL-2.0; see [LICENSE](../../LICENSE).
