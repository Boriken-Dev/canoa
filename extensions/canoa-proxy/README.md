# canoa-proxy

A local proxy for Canoa, and the worked example of an extension that has the host run a process. A `host_daemon` runs a
loopback HTTPS (CONNECT) proxy for as long as the host runs, its credential is made once by the host and kept in its secret
store, and while it is ready every program the host starts is told to use it (`HTTPS_PROXY`, `NO_PROXY`), providers read its
address under `[ext.proxy]`, and the route `localproxy` sends the host's own traffic through it.

A build that does not carry it has no local proxy. Not published; `canoa-host` carries it. Every export is listed in
[`AGENTS.md`](AGENTS.md).

## Development

```sh
cargo test -p canoa-proxy
cargo build -p canoa-proxy --example standin   # the program a test runs as the daemon
```

## License

MPL-2.0; see [LICENSE](../../LICENSE).
