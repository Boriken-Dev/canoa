# canoa-openai

Canoa's package for OpenAI offers API-key accounts, the models and rate limits each key can read, and OpenAI speech services.
An OpenAI API key can run Codex or another program that accepts the OpenAI API. The account store holds the key as a credential.

`canoa-host` bundles the library. Every export is listed in [`AGENTS.md`](AGENTS.md).

## Development

```sh
cargo test -p canoa-openai --all-features
```

## License

MPL-2.0; see [LICENSE](../../LICENSE).
