# canoa-rust

Rust as a Store program: `rust_store`, the Rust project's own compiler, Cargo and standard library (channels `stable` and `beta`, and any version an entry names). The Store checks each archive against the SHA-256 the project's channel manifest lists and merges them into one toolchain folder you own. No `rustup` runs and nothing is written outside the Store's folder.

Not published; `canoa-host` depends on it and offers its library from `bundled.rs`.

Every export is listed in [`AGENTS.md`](AGENTS.md).

## Development

```sh
cargo test -p canoa-rust
```

## License

MPL-2.0; see [LICENSE](../../LICENSE).
