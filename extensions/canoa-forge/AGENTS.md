# `canoa-forge` API header

MSRV Rust 1.89. Version `0.0.0-alpha.0`, unpublished. The crate forbids unsafe code.

```rust
pub const LIBRARY: &str = "canoa-forge";
pub struct ForgeSource;
pub fn library(host: guatiao::library::Host) -> Option<LibraryParts>;
```

`library` registers `ForgeSource` as content source `forge`. It uses `batey_net::network::Network` for metadata and advertises download endpoints for public forges.

- `github://[host/]owner/repo[/path][?ref=REV]`, `gitlab://[host/]owner/repo[/path][?ref=REV]` and `gitea://[host/]owner/repo[/path][?ref=REV]` read repositories. `repo://host/owner/repo[/path][?ref=REV]` chooses the provider for github.com, gitlab.com or codeberg.org.
- A ref can be a branch, a tag or a complete Git SHA-1. Omitting it follows the default branch. Listings are paged and use the same commit across pages. Regular files report the publisher's `git_blob` digest.
- `github-release://[host/]owner/repo[/TAG|/latest][/ASSET]` lists releases or their assets. Opening a release or release listing returns its JSON metadata. Opening an asset returns its bytes or download locator. A `sha256:` asset digest is published as SHA-256. Resolving `latest` fixes the tag.
- A user-supplied custom host uses HTTPS. Its files are delivered inline within the caller's limit.

## Spanish

`pub const SPANISH: &[(&str, &str)]` holds the `(English, Spanish)` pairs of the texts a person reads in what this crate describes (titles, help, field titles and descriptions, enum labels). `canoa-host` merges it with the other crates' tables (`canoa::texts`) and answers in Spanish where the application asks for it; a text with no word stays English, and a test of `canoa-host` fails for one a description says that no table has.
