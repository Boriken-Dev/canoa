# `canoa-rust` — API header

Header-file-style reference for `canoa-rust`: Rust for Canoa in one crate, so it can be used without reading its source. It ships inside the package and is self-contained. Development documentation lives with the source at <https://github.com/Boriken-Dev/canoa>.

MSRV Rust 1.89. Version `0.0.0-alpha.0`, not published (`publish = false`). No Cargo features. `#![forbid(unsafe_code)]`. Depends on `canoa` (features `content`, `store`), `coqui-acp-api`, `guatiao`, `guatiao-intake`, `serde`, `toml`.

## Exports

```rust
pub const LIBRARY: &str = "canoa-rust";   // the name the library is registered under
pub const RUST_ORIGIN: &str = "https://static.rust-lang.org/dist/";   // where the manifests and archives are served (also `OFFICIAL`)
pub const SOURCE: &str = "rust_releases";   // the catalog generator's id
pub const CHANNELS: [&str; 2] = ["stable", "beta"];   // the first is the default
pub const COMPONENTS: [&str; 3] = ["rustc", "cargo", "rust-std"];   // what a toolchain is made of

#[derive(Debug, Default, Clone, Copy)]
pub struct RustRecipe;
impl canoa::store::recipe::Recipe for RustRecipe { /* every required method */ }

pub struct RustReleases;   // catalog generator `rust_releases`
pub struct RustSettings { pub versions: Option<String> }   // the generator's form; `named() -> Result<Vec<String>, ProviderError>`
pub struct Manifest;   // a channel manifest as far as the catalog reads it
pub fn parse_manifest(text: &str) -> Result<Manifest, ProviderError>;
pub fn catalog_of(origin: &str, manifests: &[(Option<&str>, Manifest)]) -> Result<ReleasesCatalog, ProviderError>;
pub fn read_catalog(origin: &str, versions: &[String], read: impl Fn(&str, u64) -> Result<String, ProviderError>) -> Result<ReleasesCatalog, ProviderError>;
pub fn content_catalog(origin: &str, versions: &[String], host: &Object<dyn ContentHost>) -> Result<ReleasesCatalog, ProviderError>;
pub fn merge_components(staging: &Path) -> Result<(), ProviderError>;   // what the recipe's last install step does
pub fn library(...);   // offers `RustStore` (`rust_store`) and the generator
```

- `RustRecipe`: the toolchain of one platform as a Store program, `rust_store`. Its three archives (`rustc`, `cargo`, `rust-std` of the platform's target) are each downloaded, checked, unpacked into `components/<name>` and, as the install's last step, merged into one `toolchain/` folder (a file two archives hold is refused); it starts from `toolchain/bin/rustc`. The host puts the folder's `rustc`, `cargo` and `rustdoc` on the `PATH` of what it starts. Windows, Linux and macOS on x86_64 and aarch64 (a target whose standard library the manifest lists as unavailable is not offered). `rustup` is never run, no profile or registry is touched and nothing is written outside the Store's folder; Cargo's own home (`~/.cargo`, registry and caches) stays where Cargo puts it. The install's notices say that compiling needs a linker this toolchain does not carry.
- The releases are the catalog of its scope (`rust`): `RustReleases` (a `catalog_generator`, id `rust_releases`, default label `rustlang`, source `https://static.rust-lang.org/dist/`) reads `channel-rust-stable.toml` and `channel-rust-beta.toml` for each channel's head and `channel-rust-<version>.toml` for each version the entry's `versions` field names (spaces or commas), so an entry pins versions. A manifest's archive addresses under the project's folder are read as the entry's own source, which is how a mirror (`[store.rust.catalogs.<label>]` with `generator = "rust_releases"`, its `source` and the mirror's address in `endpoints`) serves the files; an entry's `pin` and `ttl` apply as for any catalog.
- The digests are the manifest's `hash` of each `.tar.gz`, read over TLS from the source; the manifest's detached signature is not checked, and the plan's notice says so.
- Update, version and removal are the Store's own: a copy found on the `PATH` is classified (`rustup update` for `~/.cargo/bin` and `.rustup`, `brew upgrade rust` for Homebrew, otherwise not updatable from here), the host's copy reports its version from `rustc --version`, and removing it deletes the version's folder.
- `RustStore` is made by `canoa::store_provider!` and offered by this crate's library under the name `rust_store`; `canoa-host` names the library in one line of `bundled.rs` and derives its runtime, `PATH`, command and secret-program lists from what the registered stores describe.

## Spanish

`pub const SPANISH: &[(&str, &str)]` holds the `(English, Spanish)` pairs of the texts a person reads in what this crate describes (titles, help, field titles and descriptions, enum labels). `canoa-host` merges it with the other crates' tables (`canoa::texts`) and answers in Spanish where the application asks for it; a text with no word stays English, and a test of `canoa-host` fails for one a description says that no table has.
