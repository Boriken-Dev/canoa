# canoa-guacara

The vaults of [Guácara](https://github.com/Boriken-Dev/guacara) as secret providers of Canoa: a sealed file, the system's store,
Bitwarden, the vaults another program or a paired machine shares, and any other provider of Guácara's kind that a library of yours has.
A secret's name is an item of the vault, read when it is asked for. Canoa puts items of its own there when you choose the vault to keep
secrets in. It changes an item it did not make, uses a browser's session, or asks for a vault from a program an agent started only where
the entry says so. The logins of Canoa's accounts are items there too, with who uses each one now.

`canoa-host` carries it, and opens the system's store or, where there is none, a sealed file in its own folder; any other vault only
when an entry of `[secrets.providers]` names it. Not published. Every export and rule is in
[`AGENTS.md`](AGENTS.md).

## Development

```sh
cargo test -p canoa-guacara   # over a vault in memory, never your own
```

## License

MPL-2.0; see [LICENSE](../../LICENSE).
