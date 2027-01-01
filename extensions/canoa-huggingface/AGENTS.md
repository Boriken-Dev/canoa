# `canoa-huggingface` API header

MSRV Rust 1.89. Version `0.0.0-alpha.0`, unpublished. The crate forbids unsafe code.

```rust
pub const LIBRARY: &str = "canoa-huggingface";
pub struct HuggingFace;
pub fn library(host: guatiao::library::Host) -> Option<LibraryParts>;
```

`library` registers `HuggingFace` as content source `huggingface`. It serves `hf://[datasets/|spaces/]owner/name[/path][?ref=REV]`. A URI without a repository kind names a model repository. The optional ref follows a branch or tag, or fixes a full Git commit id. An omitted ref follows the Hub's default. Opening `hf://owner?search=TEXT` reads the published model index and opening a repository root returns its JSON description with file sizes and digests.

Listings use the Hub tree API and keep the resolved commit across pages. Files report the published SHA-256 from `lfs.oid` or the Git blob id for a regular file. `open` returns a commit-specific HTTPS locator so the host can download through its network settings.

Hub metadata requests use the `batey_net::network::Network` from `canoa::network::current()`.

## Spanish

`pub const SPANISH: &[(&str, &str)]` holds the `(English, Spanish)` pairs of the texts a person reads in what this crate describes (titles, help, field titles and descriptions, enum labels). `canoa-host` merges it with the other crates' tables (`canoa::texts`) and answers in Spanish where the application asks for it; a text with no word stays English, and a test of `canoa-host` fails for one a description says that no table has.
