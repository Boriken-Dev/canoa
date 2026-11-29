# canoa-ntfy

Canoa's phone push notifier. It posts each notice the host tells the person about to a [ntfy](https://ntfy.sh)-style server, which
pushes it to the phone subscribed to the topic, and for an approval it adds two buttons whose answer the host reads back from a
reply topic of its own.

A build that does not carry it has no phone notifier. Not published; `canoa-host` carries it. Every export is listed in
[`AGENTS.md`](AGENTS.md).

## Development

```sh
cargo test -p canoa-ntfy --all-features
```

## License

MPL-2.0; see [LICENSE](../../LICENSE).
