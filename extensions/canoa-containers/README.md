# canoa-containers

Containers for Canoa's portal. It offers the `docker` provider of the `instance_controller` kind, which runs each person's host in a
container of a Docker or Podman engine, made and ended through the engine's HTTP API, and the small client of that API it is made on.

A build that does not carry it can run a person's host only as their own account. Not published; `canoa-host` carries it. Every
export is listed in [`AGENTS.md`](AGENTS.md).

## Development

```sh
cargo test -p canoa-containers --all-features
```

The tests run against a stand-in engine on loopback; no engine is needed. One test needs a real Docker or Podman engine and is
ignored without `CANOA_TEST_CONTAINER_ADDRESS` and `CANOA_TEST_CONTAINER_IMAGE`.

## License

MPL-2.0; see [LICENSE](../../LICENSE).
