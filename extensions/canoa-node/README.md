# canoa-node

Node.js as a Store program: `node_store`, nodejs.org's own builds (channels `lts` and `current`), each file checked against the `SHASUMS256.txt` of its release and unpacked into the Store's folder as `node`.

Not published; `canoa-host` depends on it and offers its library from `bundled.rs`.

The library also serves `npm:` package URIs. They follow a distribution tag or pin an exact version and expose the tarball and its published integrity.

Every export is listed in [`AGENTS.md`](AGENTS.md).

## Development

```sh
cargo test -p canoa-node
```

## License

MPL-2.0; see [LICENSE](../../LICENSE).
