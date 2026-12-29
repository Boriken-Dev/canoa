# `guacara-secrets-remote` — API header

Header-file-style reference for the `guacara-secrets-remote` crate. It ships inside the package and is self-contained.
Development documentation lives with the source at <https://github.com/Boriken-Dev/guacara>.

No Cargo features. MSRV 1.89, edition 2024. Depends on `guacara-api` and `guacara-link`. The crate forbids `unsafe`.

```rust
#[derive(Provider)]   // id "remote", name "Another Guácara", config = RemoteSettings
pub struct Remote;                                   // SecretProvider; Debug
Remote::over(guacara_link::Dialer) -> Remote
impl TryFrom<RemoteSettings> for Remote { type Error = ProviderError; }   // connects to nothing, opens no file
pub struct RemoteSettings { pub address: String /* HOST:PORT */, pub peer: String /* sha256:... */,
                            pub identity: Option<PathBuf> /* guacara_link::Identity::default_path() */ }
```

- `describe`: `can_list`, `can_look`, `can_write`, `relays`; it writes and removes, and every other slot is unsupported.
  Whether this machine may is the other's to say: `Refused`. A write or a removal is asked for once; `Unreachable` then
  says that it may have been done. `state` is always unlocked: the locks are
  the other machine's, and an item behind one answers `Unavailable` ("locked at the other machine").
- An item's id is `<their instance>/<their item>`, so a reference escapes the slash: `secret:desk/vault%2Fgithub#password`.
- `Refused`: not granted, not confirmed, or the machine at `address` is not `peer`. `Unreachable`: not there, the link
  ended, or no answer within 150 seconds (or the caller's `deadline_ms`).
- One link is held and made again when it ended. The connection is made directly, not through the host.
