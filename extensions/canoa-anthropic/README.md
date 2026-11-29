# canoa-anthropic

Canoa's package for an Anthropic API key: one account kind that provides the Anthropic Messages API to Claude Code and to every other
program that takes it, on one key.

A person makes the account by setting a key, optionally with the address of a gateway that serves the same API. The account lists the
key's models and reports its rate limits (and, behind a gateway, the key's budget).
Not published; `canoa-host` carries it. Every export is listed in [`AGENTS.md`](AGENTS.md).

## Development

```sh
cargo test -p canoa-anthropic --all-features
```

## License

MPL-2.0; see [LICENSE](../../LICENSE).
